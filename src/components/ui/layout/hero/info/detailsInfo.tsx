import {
  Grid,
  useTheme,
  Snackbar,
  Alert,
  Box,
  Typography,
  IconButton,
  Menu,
  MenuItem,
  Tooltip,
  useMediaQuery,
} from '@mui/material';
import { useEffect, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import PlayArrowRoundedIcon from '@mui/icons-material/PlayArrowRounded';
import BookmarkIcon from '@mui/icons-material/Bookmark';
import BookmarkBorderIcon from '@mui/icons-material/BookmarkBorder';
import TrackChangesIcon from '@mui/icons-material/TrackChanges';
import RemoveDoneIcon from '@mui/icons-material/RemoveDone';
import CheckIcon from '@mui/icons-material/Check';
import BookmarkAddIcon from '@mui/icons-material/BookmarkAdd';
import DownloadIcon from '@mui/icons-material/Download';
import {
  fetchDownloadedChapters,
  ChapterContextMenu,
  downloadChapter,
  useDownloadQueue,
  saveReadingHistoryEvent,
  deleteChapterHistory,
} from '~/components';
import { DetailsCover } from './detailsCover';
import { DetailsHeader } from './detailsHeader';
import { DetailsChapters } from './detailsChapters';
import { ImagePreview } from './imagePreview';

interface DetailsInfoProps {
  title: string;
  altTitle?: string;
  author?: string;
  status?: string;
  genres?: string[];
  description?: string;
  cover?: string;
  chapters?: any[];
  firstChapter?: any;
  chapterPage: number;
  chapterPerPage: number;
  chapterTotal: number;
  hasMoreChapters: boolean;
  onChapterPageChange: (page: number) => void;
  sortOrder: 'newest' | 'oldest';
  onSortOrderChange: (order: 'newest' | 'oldest') => void;
  extensionId?: string;
  id?: string;
  comicId?: number;
  sourceLink?: string;
  onChapterClick?: (chapter: any) => void;
  tags?: any[];
  onAddToLibrary?: (tag?: any) => void;
  onRemoveFromLibrary?: () => void;
  onOpenTracking?: () => void;
  onChapterReadToggle?: (chapter: any) => void;
  isSaving?: boolean;
  isInLibrary?: boolean;
  isTracking?: boolean;
}

export function DetailsInfo({ 
  title, 
  altTitle, 
  genres, 
  description, 
  cover, 
  chapters = [], 
  firstChapter,
  chapterPage,
  chapterPerPage,
  chapterTotal,
  hasMoreChapters,
  onChapterPageChange,
  sortOrder,
  onSortOrderChange,
  extensionId,
  id,
  comicId,
  sourceLink,
  onChapterClick,
  tags = [],
  onAddToLibrary,
  onRemoveFromLibrary,
  onOpenTracking,
  onChapterReadToggle,
  isSaving = false,
  isInLibrary = false,
  isTracking = false,
}: DetailsInfoProps) {
  const theme = useTheme();
  const isMobile = useMediaQuery(theme.breakpoints.down('sm'));
  const queryClient = useQueryClient();
  const mobileActionSx = {
    width: 44,
    height: 44,
    borderRadius: 2,
    border: '1px solid',
    borderColor: theme.palette.divider,
    bgcolor: theme.palette.mode === 'dark' ? 'rgba(26, 22, 24, 0.35)' : 'rgba(255, 255, 255, 0.35)',
    backdropFilter: 'blur(16px) saturate(150%)',
    WebkitBackdropFilter: 'blur(16px) saturate(150%)',
  };
  const [showFullDescription, setShowFullDescription] = useState(false);
  const [contextMenu, setContextMenu] = useState<{
    mouseX: number;
    mouseY: number;
    chapter: any;
    chapterId: string;
    isRead: boolean;
  } | null>(null);
  const [longPressTimer, setLongPressTimer] = useState<number | null>(null);
  const [snackbar, setSnackbar] = useState<{ open: boolean; message: string; severity: 'success' | 'error' }>({
    open: false,
    message: '',
    severity: 'success',
  });
  const [tagMenuAnchor, setTagMenuAnchor] = useState<null | HTMLElement>(null);
  const [previewOpen, setPreviewOpen] = useState(false);
  const [selectionMode, setSelectionMode] = useState(false);
  const [selectedChapterIds, setSelectedChapterIds] = useState<Set<string>>(new Set());
  const [downloadAnchor, setDownloadAnchor] = useState<null | HTMLElement>(null);
  const { startDownload } = useDownloadQueue();

  const chapterKeyOf = (chapter: any) => String(chapter.id ?? chapter.number);

  const exitSelection = () => {
    setSelectionMode(false);
    setSelectedChapterIds(new Set());
    setDownloadAnchor(null);
  };

  const handleToggleSelect = (chapter: any) => {
    const key = chapterKeyOf(chapter);
    setSelectedChapterIds((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      if (next.size === 0) setSelectionMode(false);
      return next;
    });
  };

  useEffect(() => {
    window.dispatchEvent(new CustomEvent('wz:chapter-selection', { detail: selectionMode }));
    return () => {
      if (selectionMode) {
        window.dispatchEvent(new CustomEvent('wz:chapter-selection', { detail: false }));
      }
    };
  }, [selectionMode]);

  useEffect(() => {
    if (!selectionMode) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null;
      if (!target) return;
      if (target.closest('[data-chapter-list]') || target.closest('[data-selection-bar]')) return;
      setSelectionMode(false);
      setSelectedChapterIds(new Set());
      setDownloadAnchor(null);
    };
    document.addEventListener('pointerdown', onPointerDown);
    return () => document.removeEventListener('pointerdown', onPointerDown);
  }, [selectionMode]);

  const selectedChapters = chapters.filter((c: any) => selectedChapterIds.has(chapterKeyOf(c)));

  const markSelectedRead = async (read: boolean) => {
    if (!extensionId || !id) return;
    const targets = selectedChapters;
    for (const chapter of targets) {
      const chapterNumber = Number(chapter.number ?? chapter.id ?? 0);
      const chapterSlug = String(chapter.slug ?? chapter.number ?? chapter.id);
      if (read) {
        await saveReadingHistoryEvent({
          extension_id: extensionId,
          id,
          chapter_number: chapterNumber,
          chapter_slug: chapterSlug,
          title: chapter.title,
          page_number: 1,
          cover,
        }).catch(() => null);
      } else {
        await deleteChapterHistory(extensionId, id, chapterSlug).catch(() => null);
      }
    }
    void queryClient.invalidateQueries({ queryKey: ['readingHistory'] });
    void queryClient.invalidateQueries({ queryKey: ['reading_history'] });
    exitSelection();
  };

  const downloadFromSelection = (count: number) => {
    setDownloadAnchor(null);
    const ordered = sortedChapters;
    const firstIndex = Math.max(
      0,
      ordered.findIndex((c: any) => selectedChapterIds.size === 0 || selectedChapterIds.has(chapterKeyOf(c))),
    );
    const slice = count <= 0 ? ordered.slice(firstIndex) : ordered.slice(firstIndex, firstIndex + count);
    for (const chapter of slice) {
      const chapterNumber = Number(chapter.number ?? chapter.id ?? 0);
      const input = {
        extension_id: extensionId || '',
        source_link: sourceLink || '',
        id: id || '',
        chapter_number: chapterNumber,
        chapter_slug: String(chapter.slug ?? chapter.number ?? chapter.id),
        chapter_title: chapter.title || `Chapter ${chapterNumber}`,
        comic_title: title,
        comic_id: comicId ?? 0,
      };
      void startDownload(input as any, () => downloadChapter(input as any)).catch(() => null);
    }
    exitSelection();
  };

  const { data: downloadedData } = useQuery({
    queryKey: ['downloadedChapters', title],
    queryFn: () => fetchDownloadedChapters(title),
    enabled: !!title,
    retry: false,
    staleTime: 30_000,
  });

  const isChapterDownloaded = (chapter: any) => {
    const result = downloadedData as any;
    if (!result || !Array.isArray(result.chapters)) return false;
    const chapterNumber = Number(chapter.number ?? chapter.id ?? 0);
    return result.chapters.some((c: any) => {
      if (c.chapter_number !== null && c.chapter_number !== undefined && c.chapter_number === chapterNumber) return true;
      if (chapter.title && c.title && c.title.toLowerCase() === chapter.title.toLowerCase()) return true;
      if (chapter.slug && c.title && c.title.toLowerCase() === String(chapter.slug).toLowerCase()) return true;
      if (chapter.id && c.title && c.title.toLowerCase() === String(chapter.id).toLowerCase()) return true;
      if (chapter.number != null && c.title && String(c.title).toLowerCase() === String(chapter.number).toLowerCase()) return true;
      return false;
    });
  };

  const handleDownloadDeleted = () => {
    void queryClient.invalidateQueries({ queryKey: ['downloadedChapters'] });
  };

  const handleAddClick = (event: React.MouseEvent<HTMLElement>) => {
    if (tags && tags.length > 0) {
      setTagMenuAnchor(event.currentTarget);
    } else {
      onAddToLibrary?.();
    }
  };

  const handleTagSelect = (tag: any) => {
    setTagMenuAnchor(null);
    onAddToLibrary?.(tag);
  };

  // The backend returns this page already sorted using the selected order.
  const sortedChapters = chapters;

  const toggleSort = () => {
    onSortOrderChange(sortOrder === 'newest' ? 'oldest' : 'newest');
  };

  const toggleDescription = () => {
    setShowFullDescription(!showFullDescription);
  };

  const truncatedDescription = (description ?? '') && (description ?? '').length > 300 
    ? (description ?? '').slice(0, 300) + '...' 
    : (description ?? '');

  const getFirstChapter = () => {
    if (firstChapter) return firstChapter;
    if (!chapters || chapters.length === 0) return null;
    return chapters
      .filter((c: any) => !c.is_locked)
      .sort((a, b) => (a.number || 0) - (b.number || 0))[0] ?? null;
  };

  const handleReadFirst = () => {
    const firstChapter = getFirstChapter();
    if (firstChapter && onChapterClick) {
      onChapterClick(firstChapter);
    }
  };

  const handleContextMenu = (event: React.MouseEvent, chapter: any) => {
    event.preventDefault();
    event.stopPropagation();
    const chapterId = String(chapter.id || chapter.number);
    setContextMenu({
      mouseX: event.clientX,
      mouseY: event.clientY,
      chapter,
      chapterId,
      isRead: chapter.read || false,
    });
  };

  const handleCloseContextMenu = () => {
    setContextMenu(null);
  };

  const handleToggleRead = async () => {
    if (!contextMenu) return;
    const { chapter } = contextMenu;
    if (onChapterReadToggle) {
      onChapterReadToggle(chapter);
    }
    handleCloseContextMenu();
  };

  const handleCloseSnackbar = () => {
    setSnackbar({ ...snackbar, open: false });
  };

  const handleTouchStart = (chapter: any, event?: React.TouchEvent) => {
    if (longPressTimer !== null) window.clearTimeout(longPressTimer);
    const touch = event?.touches?.[0];
    const x = touch?.clientX ?? window.innerWidth / 2;
    const y = touch?.clientY ?? window.innerHeight / 2;
    const chapterId = String(chapter.id || chapter.number);
    const timer = window.setTimeout(() => {
      setLongPressTimer(null);
      setContextMenu({
        mouseX: x,
        mouseY: y,
        chapter,
        chapterId,
        isRead: chapter.read || false,
      });
    }, 500);
    setLongPressTimer(timer);
  };

  const handleTouchEnd = () => {
    if (longPressTimer !== null) {
      window.clearTimeout(longPressTimer);
      setLongPressTimer(null);
    }
  };

  useEffect(() => {
    if (!contextMenu) return;
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null;
      if (!target) return;
      if (target.closest('[data-chapter-seq]')) return;
      if (target.closest('[role="menu"]')) return;
      if (target.closest('[role="menuitem"]')) return;
      setContextMenu(null);
    };
    document.addEventListener('pointerdown', handlePointerDown, true);
    return () => document.removeEventListener('pointerdown', handlePointerDown, true);
  }, [contextMenu]);

  const formatTimeAgo = (dateString: string): string => {
    if (!dateString) return '';
    try {
      const date = new Date(dateString);
      if (isNaN(date.getTime())) return '';
      const now = new Date();
      const diffMs = now.getTime() - date.getTime();
      const diffSec = Math.floor(diffMs / 1000);
      const diffMin = Math.floor(diffSec / 60);
      const diffHour = Math.floor(diffMin / 60);
      const diffDay = Math.floor(diffHour / 24);
      const diffMonth = Math.floor(diffDay / 30);
      const diffYear = Math.floor(diffDay / 365);
      if (diffYear > 0) return `${diffYear} year${diffYear > 1 ? 's' : ''} ago`;
      if (diffMonth > 0) return `${diffMonth} month${diffMonth > 1 ? 's' : ''} ago`;
      if (diffDay > 0) return `${diffDay} day${diffDay > 1 ? 's' : ''} ago`;
      if (diffHour > 0) return `${diffHour} hour${diffHour > 1 ? 's' : ''} ago`;
      if (diffMin > 0) return `${diffMin} minute${diffMin > 1 ? 's' : ''} ago`;
      return 'Just now';
    } catch {
      return '';
    }
  };

  return (
    <>
      {isMobile && (
        <Box sx={{ mb: 2 }}>
          <Box sx={{ display: 'flex', alignItems: 'flex-start', gap: 1.5 }}>
            {cover ? (
              <Box
                component="img"
                src={cover}
                alt={title}
                referrerPolicy="no-referrer"
                onClick={() => setPreviewOpen(true)}
                sx={{ width: 84, aspectRatio: '2/3', objectFit: 'cover', borderRadius: 1.5, flexShrink: 0, cursor: 'pointer' }}
              />
            ) : (
              <Box
                sx={{
                  width: 84,
                  aspectRatio: '2/3',
                  borderRadius: 1.5,
                  bgcolor: 'action.hover',
                  border: '1px dashed',
                  borderColor: 'divider',
                  flexShrink: 0,
                }}
              />
            )}
            <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.25, minWidth: 0, flex: 1 }}>
              <Typography
                variant="h6"
                sx={{ color: 'text.primary', fontWeight: 'bold', fontSize: '1.2rem', lineHeight: 1.25 }}
              >
                {title}
              </Typography>
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
                <Tooltip title="Read first" enterTouchDelay={300} leaveTouchDelay={1500}>
                  <IconButton
                    onClick={handleReadFirst}
                    disabled={!(firstChapter || (chapters && chapters.length > 0))}
                    aria-label="Read first"
                    sx={{ ...mobileActionSx, color: 'text.primary' }}
                  >
                    <PlayArrowRoundedIcon />
                  </IconButton>
                </Tooltip>
                {isInLibrary ? (
                  <Tooltip title="Remove from library" enterTouchDelay={300} leaveTouchDelay={1500}>
                    <IconButton
                      onClick={onRemoveFromLibrary}
                      aria-label="Remove from library"
                      sx={{ ...mobileActionSx, color: 'text.primary' }}
                    >
                      <BookmarkIcon />
                    </IconButton>
                  </Tooltip>
                ) : (
                  <Tooltip title="Add to library" enterTouchDelay={300} leaveTouchDelay={1500}>
                    <IconButton
                      onClick={handleAddClick}
                      disabled={isSaving}
                      aria-label="Add to library"
                      sx={{ ...mobileActionSx, color: 'text.primary' }}
                    >
                      <BookmarkBorderIcon />
                    </IconButton>
                  </Tooltip>
                )}
                <Tooltip title="Track" enterTouchDelay={300} leaveTouchDelay={1500}>
                  <IconButton
                    onClick={() => onOpenTracking?.()}
                    disabled={isSaving}
                    aria-label="Track"
                    sx={{ ...mobileActionSx, color: 'text.primary' }}
                  >
                    <TrackChangesIcon />
                  </IconButton>
                </Tooltip>
              </Box>
            </Box>
          </Box>
          <Menu
            anchorEl={tagMenuAnchor}
            open={!!tagMenuAnchor}
            onClose={() => setTagMenuAnchor(null)}
          >
            {tags.map((tag: any) => (
              <MenuItem key={tag.id} onClick={() => handleTagSelect(tag)}>
                {tag.name}
              </MenuItem>
            ))}
          </Menu>
        </Box>
      )}

      <Grid container spacing={4} alignItems="flex-start">
        {!isMobile && (
          <Grid item xs={12} sm={4} md={3}>
            <DetailsCover
              cover={cover}
              title={title}
              chapters={firstChapter ? [firstChapter] : chapters}
              isInLibrary={isInLibrary}
              isSaving={isSaving}
              isTracking={isTracking}
              tags={tags}
              onReadFirst={handleReadFirst}
              onAddClick={handleAddClick}
              onRemoveFromLibrary={onRemoveFromLibrary}
              onOpenTracking={onOpenTracking}
              tagMenuAnchor={tagMenuAnchor}
              setTagMenuAnchor={setTagMenuAnchor}
              handleTagSelect={handleTagSelect}
              onOpenPreview={() => setPreviewOpen(true)}
            />
          </Grid>
        )}

        <Grid item xs={12} sm={isMobile ? 12 : 8} md={9}>
          <DetailsHeader
            title={title}
            hideTitle={isMobile}
            altTitle={altTitle}
            genres={genres}
            description={description}
            isInLibrary={isInLibrary}
            showFullDescription={showFullDescription}
            toggleDescription={toggleDescription}
            truncatedDescription={truncatedDescription}
          />
          <DetailsChapters
            chapters={chapters}
            sortedChapters={sortedChapters}
            totalChapters={chapterTotal}
            chapterPage={chapterPage}
            chapterPerPage={chapterPerPage}
            hasMoreChapters={hasMoreChapters}
            onChapterPageChange={onChapterPageChange}
            extensionId={extensionId}
            id={id}
            comicId={comicId}
            sourceLink={sourceLink}
            comicTitle={title}
            isInLibrary={isInLibrary}
            onChapterClick={onChapterClick}
            onAddClick={handleAddClick}
            onRemoveFromLibrary={onRemoveFromLibrary}
            isChapterDownloaded={isChapterDownloaded}
            onDownloadDeleted={handleDownloadDeleted}
            sortOrder={sortOrder}
            toggleSort={toggleSort}
            onContextMenu={handleContextMenu}
            onTouchStart={handleTouchStart}
            onTouchEnd={handleTouchEnd}
            formatTimeAgo={formatTimeAgo}
            selectionMode={selectionMode}
            selectedChapterIds={selectedChapterIds}
            onToggleSelect={handleToggleSelect}
            hideFavorite={isMobile}
          />
        </Grid>
      </Grid>

      {selectionMode && (
        <Box
          data-selection-bar="true"
          sx={{
            position: 'fixed',
            bottom: { xs: 0, sm: 24 },
            left: '50%',
            transform: 'translateX(-50%)',
            zIndex: 1400,
            display: 'flex',
            alignItems: 'center',
            gap: 1,
            width: { xs: '100%', sm: 'auto' },
            justifyContent: 'center',
            px: 2,
            py: 1.25,
            borderRadius: { xs: 0, sm: 3 },
            border: '1px solid',
            borderColor: 'divider',
            bgcolor: theme.palette.mode === 'dark' ? 'rgba(26, 22, 24, 0.55)' : 'rgba(255, 255, 255, 0.55)',
            backdropFilter: 'blur(20px) saturate(150%)',
            WebkitBackdropFilter: 'blur(20px) saturate(150%)',
            boxShadow: '0 8px 30px rgba(0, 0, 0, 0.25)',
          }}
        >
          <Typography variant="caption" sx={{ color: 'text.secondary', mr: 1 }}>
            {selectedChapterIds.size} selected
          </Typography>
          <Tooltip title="Mark as read">
            <IconButton onClick={() => void markSelectedRead(true)} sx={{ color: 'text.primary' }}>
              <CheckIcon />
            </IconButton>
          </Tooltip>
          <Tooltip title="Mark as unread">
            <IconButton onClick={() => void markSelectedRead(false)} sx={{ color: 'text.primary' }}>
              <RemoveDoneIcon />
            </IconButton>
          </Tooltip>
          <Tooltip title="Add to library">
            <IconButton
              onClick={(e) => {
                handleAddClick(e);
                exitSelection();
              }}
              sx={{ color: 'text.primary' }}
            >
              <BookmarkAddIcon />
            </IconButton>
          </Tooltip>
          <Tooltip title="Download">
            <IconButton
              onClick={(e) => setDownloadAnchor(e.currentTarget)}
              sx={{ color: 'text.primary' }}
            >
              <DownloadIcon />
            </IconButton>
          </Tooltip>
          <Menu
            anchorEl={downloadAnchor}
            open={Boolean(downloadAnchor)}
            onClose={() => setDownloadAnchor(null)}
          >
            <MenuItem onClick={() => downloadFromSelection(5)}>Download 5 chapters</MenuItem>
            <MenuItem onClick={() => downloadFromSelection(10)}>Download 10 chapters</MenuItem>
            <MenuItem onClick={() => downloadFromSelection(25)}>Download 25 chapters</MenuItem>
            <MenuItem onClick={() => downloadFromSelection(0)}>Download all from here</MenuItem>
          </Menu>
        </Box>
      )}

      <ImagePreview
        open={previewOpen}
        src={cover}
        title={title}
        onClose={() => setPreviewOpen(false)}
      />

      <ChapterContextMenu
        open={contextMenu !== null}
        anchorPosition={contextMenu ? { top: contextMenu.mouseY, left: contextMenu.mouseX } : null}
        chapterId={contextMenu?.chapterId || null}
        isFavorite={false}
        isRead={contextMenu?.isRead || false}
        onClose={handleCloseContextMenu}
        onToggleFavorite={() => {}}
        onToggleRead={handleToggleRead}
      />

      <Snackbar
        open={snackbar.open}
        autoHideDuration={6000}
        onClose={handleCloseSnackbar}
        anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }}
      >
        <Alert
          onClose={handleCloseSnackbar}
          severity={snackbar.severity}
          sx={{
            bgcolor: theme.palette.background.paper,
            color: theme.palette.text.primary,
            borderRadius: 2,
            '& .MuiAlert-icon': { 
              color: snackbar.severity === 'success' ? theme.palette.success.main : theme.palette.error.main 
            },
          }}
        >
          {snackbar.message}
        </Alert>
      </Snackbar>
    </>
  );
}
