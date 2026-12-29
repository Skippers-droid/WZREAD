import { Box, Typography, Chip, Button, Menu, MenuItem, Dialog, DialogTitle, DialogContent, DialogActions, TextField } from '@mui/material';
import { useEffect, useRef, useState, ReactNode } from 'react';
import { FONT_FAMILIES } from '~/components/theme/overrides';
import { FONT_SIZE_VALUES } from '~/components/ui/layout/sidebar/ReadingDrawer';
import type { ProcessedParagraph, NovelReadingSettings, AppFont, ComicDisplaySettings } from '~/components';
import { ComicPageOverlay, comicTranslateEngine } from '~/components/service/hooks/reader/comicTranslator';
import { novelTranslateEngine, useNovelParagraphTranslation } from '~/components/service/hooks/reader/novelTranslator';

interface ChapterContentProps {
  isNovelBook: boolean;
  isAnimeBook: boolean;
  isPagedMode: boolean;
  readingMode: string;
  novelChapter: any;
  novelParagraphs: ProcessedParagraph[];
  novelSettings: NovelReadingSettings;
  font: AppFont;
  images: string[];
  currentPage: number;
  videoSource: string | null;
  setVideoSource: (url: string) => void;
  autoPlay: boolean;
  setAutoPlay: (next: boolean) => void;
  autoNext: boolean;
  setAutoNext: (next: boolean) => void;
  streams: Array<{ url: string; label: string; type: string }>;
  comicData: any;
  chapterNumber: string;
  handleNextChapter: () => void;
  handlePrevChapter: () => void;
  currentChapterNum: number;
  minChapterNum: number;
  episodeList: Array<{ number: number; slug: string; title: string }>;
  navigate: (path: string) => void;
  extensionId: string;
  id: string;
  onPrevPage: () => void;
  onNextPage: () => void;
  comicTranslate?: ComicDisplaySettings | null;
}

export function ChapterContent({
  isNovelBook,
  isAnimeBook,
  isPagedMode,
  readingMode,
  novelChapter,
  novelParagraphs,
  novelSettings,
  font,
  images,
  currentPage,
  videoSource,
  setVideoSource,
  autoPlay,
  setAutoPlay,
  autoNext,
  setAutoNext,
  streams,
  comicData,
  chapterNumber,
  handleNextChapter,
  handlePrevChapter,
  currentChapterNum,
  minChapterNum,
  episodeList,
  navigate,
  extensionId,
  id,
  onPrevPage,
  onNextPage,
  comicTranslate,
}: ChapterContentProps) {
  useEffect(() => {
    comicTranslateEngine.setChapter(`${id || 'default'}#${chapterNumber || '0'}`);
  }, [id, chapterNumber]);

  useEffect(() => {
    comicTranslateEngine.setSettings(comicTranslate ?? null);
  }, [comicTranslate]);

  useEffect(() => {
    novelTranslateEngine.setChapter(`${id || 'default'}#${chapterNumber || '0'}`);
  }, [id, chapterNumber]);

  useEffect(() => {
    const enabled = Boolean(novelSettings?.translateEnabled);
    const api = novelSettings?.translateApiUrl
      ? {
          url: novelSettings.translateApiUrl,
          key: novelSettings.translateApiKey ?? '',
          model: novelSettings.translateModel ?? '',
          from: novelSettings?.translateFrom ?? '',
          to: novelSettings?.translateTo ?? 'English',
        }
      : null;
    novelTranslateEngine.setSettings(
      enabled ? { enabled, api, depth: novelSettings?.translateDepth ?? 3 } : null,
    );
  }, [
    novelSettings?.translateEnabled,
    novelSettings?.translateFrom,
    novelSettings?.translateApiUrl,
    novelSettings?.translateApiKey,
    novelSettings?.translateModel,
    novelSettings?.translateDepth,
    novelSettings?.translateTo,
  ]);

  if (isNovelBook) {
    return (
      <>
        <Box sx={{ textAlign: 'center', pt: 3, pb: 4 }}>
          <Typography
            variant="h5"
            sx={{ color: 'text.primary', fontWeight: 'bold' }}
          >
            {novelChapter?.title || `Chapter ${chapterNumber}`}
          </Typography>
          {comicData?.title && (
            <Typography
              variant="subtitle1"
              sx={{ color: 'text.secondary', mt: 1 }}
            >
              {comicData.title}
            </Typography>
          )}
        </Box>
        {novelParagraphs.map((para: ProcessedParagraph, index: number) => (
          <NovelParagraph
            key={index}
            index={index}
            para={para}
            novelSettings={novelSettings}
            font={font}
            noteKeyBase={`${extensionId}:${id}:${chapterNumber}`}
          />
        ))}
      </>
    );
  }

  if (isAnimeBook) {
    return (
      <Box sx={{ textAlign: 'center', pt: 3, pb: 4 }}>
        <Typography
          variant="h5"
          sx={{ color: 'text.primary', fontWeight: 'bold' }}
        >
          {comicData?.title
            ? `${comicData.title} — Episode ${chapterNumber}`
            : `Episode ${chapterNumber}`}
        </Typography>
        <Box sx={{ mb: 2 }}>
          {videoSource && /\.mp4($|\?)/i.test(videoSource) ? (
            <video
              key={videoSource}
              id="anime-video-player"
              src={videoSource}
              autoPlay={autoPlay}
              controls
              playsInline
              style={{
                width: '100%',
                height: 'auto',
                display: 'block',
                margin: '0 auto',
                maxWidth: '900px',
              }}
            />
          ) : videoSource ? (
            <iframe
              key={videoSource}
              id="anime-video-player"
              src={videoSource}
              width="100%"
              height="480"
              frameBorder={0}
              allowFullScreen
              allow="autoplay; fullscreen"
              title="Episode player"
              style={{
                borderRadius: 0,
                margin: '0 auto',
                maxWidth: '900px',
                display: 'block',
              }}
            />
          ) : null}
        </Box>
        <Box sx={{ mb: 2 }}>
          {streams.map((stream) => {
            const isActiveStream = videoSource === stream.url;
            return (
              <Box
                key={`${stream.type}-${stream.url}`}
                component="span"
                sx={{ display: 'inline-flex', gap: 0.5, mr: 1, mb: 1 }}
              >
                <Chip
                  label={stream.label}
                  onClick={() => setVideoSource(stream.url)}
                  color={isActiveStream ? 'primary' : 'default'}
                  variant={isActiveStream ? 'filled' : 'outlined'}
                />
                <Chip
                  label={stream.type.toUpperCase()}
                  onClick={() => setVideoSource(stream.url)}
                  color={isActiveStream ? 'primary' : 'default'}
                  variant={isActiveStream ? 'filled' : 'outlined'}
                />
              </Box>
            );
          })}
          <Chip
            label="Auto Play"
            onClick={() => setAutoPlay(!autoPlay)}
            color={autoPlay ? 'primary' : 'default'}
            variant={autoPlay ? 'filled' : 'outlined'}
            sx={{ mr: 1, mb: 1 }}
          />
          <Chip
            label="Auto Next"
            onClick={() => setAutoNext(!autoNext)}
            color={autoNext ? 'primary' : 'default'}
            variant={autoNext ? 'filled' : 'outlined'}
            sx={{ mr: 1, mb: 1 }}
          />
        </Box>
        <Box sx={{ display: 'flex', justifyContent: 'space-between', gap: 2, mt: 3, mb: 2 }}>
          <Button
            variant="outlined"
            disabled={currentChapterNum - 1 < minChapterNum}
            onClick={handlePrevChapter}
          >
            Previous Episode
          </Button>
          <Button variant="contained" onClick={handleNextChapter}>
            Next Episode
          </Button>
        </Box>
        {episodeList.length > 0 && (
          <Box sx={{ mt: 2, textAlign: 'left' }}>
            <Typography
              variant="subtitle1"
              sx={{ color: 'text.primary', fontWeight: 'bold', mb: 1 }}
            >
              Episodes
            </Typography>
            <Box sx={{ display: 'flex', flexDirection: 'column', gap: 0.5 }}>
              {episodeList.map((ep) => (
                <Button
                  key={`${ep.number}-${ep.slug}`}
                  variant={ep.number === currentChapterNum ? 'contained' : 'outlined'}
                  onClick={() =>
                    navigate(`/chapter/${encodeURIComponent(extensionId)}/${encodeURIComponent(id)}/${encodeURIComponent(String(ep.slug || ep.number))}`)
                  }
                  sx={{ justifyContent: 'flex-start', textTransform: 'none' }}
                >
                  {ep.title || `Episode ${ep.number}`}
                </Button>
              ))}
            </Box>
          </Box>
        )}
      </Box>
    );
  }

  return (
    <>
      {images.map((image: string, index: number) => (
        <Box
          id={`page-${index}`}
          key={index}
          data-page-index={index}
          sx={{
            position: 'relative',
            width: '100%',
            display: 'flex',
            justifyContent: 'center',
            minHeight: '100px',
            ...(isPagedMode && {
              display: index === currentPage ? 'flex' : 'none',
            }),
            ...(readingMode === 'paged-rtl' && {
              direction: 'rtl',
            }),
          }}
        >
          <img
            src={image}
            referrerPolicy="no-referrer"
            alt={`Page ${index + 1}`}
            loading="lazy"
            style={{
              width: '100%',
              height: 'auto',
              display: 'block',
              borderRadius: 0,
            }}
            onError={(e) => {
              const target = e.target as HTMLImageElement;
              target.style.display = 'none';
            }}
          />
          {comicTranslate?.translateEnabled && (
            <ComicPageOverlay
              index={index}
              enabled={comicTranslate.translateEnabled && Boolean(comicTranslate.translateApiUrl)}
              active={isPagedMode && currentPage === index}
            />
          )}
          {isPagedMode && (
            <>
              <Box
                onClick={() => {
                  if (readingMode === 'paged-rtl') onNextPage();
                  else onPrevPage();
                }}
                sx={{
                  position: 'absolute',
                  left: 0,
                  top: 0,
                  bottom: 0,
                  width: '18%',
                  zIndex: 3,
                  cursor: 'pointer',
                }}
              />
              <Box
                onClick={() => {
                  if (readingMode === 'paged-rtl') onPrevPage();
                  else onNextPage();
                }}
                sx={{
                  position: 'absolute',
                  right: 0,
                  top: 0,
                  bottom: 0,
                  width: '18%',
                  zIndex: 3,
                  cursor: 'pointer',
                }}
              />
            </>
          )}
        </Box>
      ))}
    </>
  );
}

interface NovelParagraphProps {
  index: number;
  para: ProcessedParagraph;
  novelSettings: NovelReadingSettings;
  font: AppFont;
  noteKeyBase: string;
}

function NovelParagraph({ index, para, novelSettings, font, noteKeyBase }: NovelParagraphProps): ReactNode {
  const [showOriginal, setShowOriginal] = useState(false);
  const translated = useNovelParagraphTranslation(index, para.text, para.text);
  const autoTranslate = Boolean(novelSettings.translateEnabled);
  const text = autoTranslate && translated.translated && !showOriginal ? translated.translated : para.text;
  const paragraphRef = useRef<HTMLDivElement | null>(null);

  const noteStorageKey = `novel_note:${noteKeyBase}:${index}`;
  const stickyStorageKey = `novel_sticky:${noteKeyBase}:${index}`;
  const [note, setNote] = useState('');
  const [sticky, setSticky] = useState(false);
  const [menuPos, setMenuPos] = useState<{ x: number; y: number } | null>(null);
  const [noteDialogOpen, setNoteDialogOpen] = useState(false);
  const [noteDraft, setNoteDraft] = useState('');

  useEffect(() => {
    try {
      setNote(localStorage.getItem(noteStorageKey) ?? '');
      setSticky(localStorage.getItem(stickyStorageKey) === '1');
    } catch {
      setNote('');
      setSticky(false);
    }
  }, [noteStorageKey, stickyStorageKey]);

  const saveNote = (value: string) => {
    setNote(value);
    try {
      if (value.trim()) localStorage.setItem(noteStorageKey, value);
      else localStorage.removeItem(noteStorageKey);
    } catch {}
  };

  const toggleSticky = () => {
    setSticky((prev) => {
      const next = !prev;
      try {
        if (next) localStorage.setItem(stickyStorageKey, '1');
        else localStorage.removeItem(stickyStorageKey);
      } catch {}
      return next;
    });
  };

  useEffect(() => {
    if (!autoTranslate || para.type === 'heading' || para.type === 'separator') return;
    const element = paragraphRef.current;
    if (!element || typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            novelTranslateEngine.setAnchor(index);
          }
        }
      },
      { threshold: 0.3 },
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [autoTranslate, index, para.type]);

  if (para.type === 'heading') {
    return (
      <Box
        ref={paragraphRef}
        id={`page-${index}`}
        data-page-index={index}
        onContextMenu={(e) => {
          e.preventDefault();
          setMenuPos({ x: e.clientX, y: e.clientY });
          setNoteDraft(note);
        }}
        sx={{
          width: '100%',
          mt: 2,
          mb: 1,
          pl: sticky ? 1.5 : 0,
          borderLeft: sticky ? '3px solid #f5c518' : 'none',
        }}
      >
        <Typography
          variant="h6"
          sx={{
            color: 'text.primary',
            fontFamily: FONT_FAMILIES[font],
            fontWeight: 700,
            whiteSpace: 'pre-wrap',
          }}
        >
          {para.text}
        </Typography>
        <NovelParagraphAttachments
          note={note}
          sticky={sticky}
          menuPos={menuPos}
          onCloseMenu={() => setMenuPos(null)}
          onOpenEditor={() => {
            setMenuPos(null);
            setNoteDraft(note);
            setNoteDialogOpen(true);
          }}
          onClearNote={() => {
            setMenuPos(null);
            saveNote('');
          }}
          onToggleSticky={() => {
            setMenuPos(null);
            toggleSticky();
          }}
          noteDialogOpen={noteDialogOpen}
          noteDraft={noteDraft}
          onDraftChange={setNoteDraft}
          onSaveNote={() => {
            saveNote(noteDraft.trim());
            setNoteDialogOpen(false);
          }}
          onCloseEditor={() => setNoteDialogOpen(false)}
        />
      </Box>
    );
  }

  return (
    <Box
      ref={paragraphRef}
      id={`page-${index}`}
      data-page-index={index}
      onContextMenu={(e) => {
        e.preventDefault();
        setMenuPos({ x: e.clientX, y: e.clientY });
        setNoteDraft(note);
      }}
      sx={{
        position: 'relative',
        width: '100%',
        my: novelSettings.paragraphSpacing,
        pl: sticky ? 1.5 : 0,
        borderLeft: sticky ? '3px solid #f5c518' : 'none',
        opacity: 1,
        transition: 'opacity 0.2s ease',
      }}
    >
      <Typography
        variant="body1"
        paragraph
        sx={{
          color: 'text.primary',
          fontFamily: FONT_FAMILIES[font],
          fontSize: FONT_SIZE_VALUES[novelSettings.fontSize],
          lineHeight: novelSettings.lineHeight,
          whiteSpace: 'pre-wrap',
          ...(autoTranslate && translated.translated
            ? { cursor: 'pointer', userSelect: 'text' }
            : {}),
        }}
        onClick={
          autoTranslate && translated.translated
            ? () => setShowOriginal((v) => !v)
            : undefined
        }
      >
        {text}
      </Typography>
      {autoTranslate && translated.status === 'working' && (
        <Typography variant="caption" sx={{ color: 'text.secondary' }}>
          Translating...
        </Typography>
      )}
      {autoTranslate && translated.status === 'error' && (
        <Chip
          size="small"
          color="warning"
          label="Translate failed"
          onClick={() => novelTranslateEngine.retry(index)}
          sx={{ mt: 0.5 }}
        />
      )}
      <NovelParagraphAttachments
        note={note}
        sticky={sticky}
        menuPos={menuPos}
        onCloseMenu={() => setMenuPos(null)}
        onOpenEditor={() => {
          setMenuPos(null);
          setNoteDraft(note);
          setNoteDialogOpen(true);
        }}
        onClearNote={() => {
          setMenuPos(null);
          saveNote('');
        }}
        onToggleSticky={() => {
          setMenuPos(null);
          toggleSticky();
        }}
        noteDialogOpen={noteDialogOpen}
        noteDraft={noteDraft}
        onDraftChange={setNoteDraft}
        onSaveNote={() => {
          saveNote(noteDraft.trim());
          setNoteDialogOpen(false);
        }}
        onCloseEditor={() => setNoteDialogOpen(false)}
      />
    </Box>
  );
}

interface NovelParagraphAttachmentsProps {
  note: string;
  sticky: boolean;
  menuPos: { x: number; y: number } | null;
  onCloseMenu: () => void;
  onOpenEditor: () => void;
  onClearNote: () => void;
  onToggleSticky: () => void;
  noteDialogOpen: boolean;
  noteDraft: string;
  onDraftChange: (value: string) => void;
  onSaveNote: () => void;
  onCloseEditor: () => void;
}

function NovelParagraphAttachments({
  note,
  sticky,
  menuPos,
  onCloseMenu,
  onOpenEditor,
  onClearNote,
  onToggleSticky,
  noteDialogOpen,
  noteDraft,
  onDraftChange,
  onSaveNote,
  onCloseEditor,
}: NovelParagraphAttachmentsProps): ReactNode {
  return (
    <>
      <Menu
        open={Boolean(menuPos)}
        onClose={onCloseMenu}
        anchorReference="anchorPosition"
        anchorPosition={menuPos ? { top: menuPos.y, left: menuPos.x } : undefined}
      >
        <MenuItem onClick={onOpenEditor}>{note ? 'Edit note' : 'Add note'}</MenuItem>
        {note && <MenuItem onClick={onClearNote}>Remove note</MenuItem>}
        <MenuItem onClick={onToggleSticky}>{sticky ? 'Remove reading stick' : 'Mark with reading stick'}</MenuItem>
      </Menu>
      {note && (
        <Box
          onClick={onOpenEditor}
          sx={{
            mt: 1,
            px: 1.5,
            py: 1,
            borderRadius: 1,
            bgcolor: 'rgba(245, 197, 24, 0.16)',
            border: '1px solid rgba(245, 197, 24, 0.5)',
            color: 'text.primary',
            cursor: 'pointer',
            whiteSpace: 'pre-wrap',
            fontSize: '0.9rem',
          }}
        >
          {note}
        </Box>
      )}
      <Dialog open={noteDialogOpen} onClose={onCloseEditor} maxWidth="sm" fullWidth>
        <DialogTitle>Paragraph note</DialogTitle>
        <DialogContent>
          <TextField
            autoFocus
            multiline
            minRows={3}
            fullWidth
            margin="dense"
            placeholder="Write a note for this paragraph"
            value={noteDraft}
            onChange={(e) => onDraftChange(e.target.value)}
          />
        </DialogContent>
        <DialogActions>
          <Button onClick={onCloseEditor}>Cancel</Button>
          <Button onClick={onSaveNote} variant="contained">
            Save
          </Button>
        </DialogActions>
      </Dialog>
    </>
  );
}
