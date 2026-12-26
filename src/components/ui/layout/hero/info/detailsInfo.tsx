import {
  Grid,
  useTheme,
  Snackbar,
  Alert,
} from '@mui/material';
import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { fetchDownloadedChapters, ChapterContextMenu } from '~/components';
import { DetailsCover } from './detailsCover';
import { DetailsHeader } from './detailsHeader';
import { DetailsChapters } from './detailsChapters';

interface DetailsInfoProps {
  title: string;
  altTitle?: string;
  author?: string;
  status?: string;
  genres?: string[];
  description?: string;
  cover?: string;
  chapters?: any[];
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
  const queryClient = useQueryClient();
  const [showFullDescription, setShowFullDescription] = useState(false);
  const [sortOrder, setSortOrder] = useState<'newest' | 'oldest'>('newest');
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

  const { data: downloadedData } = useQuery({
    queryKey: ['downloadedChapters', title],
    queryFn: () => fetchDownloadedChapters(title),
    enabled: !!title,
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

  const sortedChapters = [...chapters].sort((a, b) => {
    const dateA = a.date ? new Date(a.date).getTime() : 0;
    const dateB = b.date ? new Date(b.date).getTime() : 0;
    if (sortOrder === 'newest') {
      return dateB - dateA || (b.number || 0) - (a.number || 0);
    } else {
      return dateA - dateB || (a.number || 0) - (b.number || 0);
    }
  });

  const toggleSort = () => {
    setSortOrder(sortOrder === 'newest' ? 'oldest' : 'newest');
  };

  const toggleDescription = () => {
    setShowFullDescription(!showFullDescription);
  };

  const truncatedDescription = (description ?? '') && (description ?? '').length > 300 
    ? (description ?? '').slice(0, 300) + '...' 
    : (description ?? '');

  const getFirstChapter = () => {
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
    setContextMenu(null);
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

  const handleLongPress = (chapter: any) => {
    const chapterId = String(chapter.id || chapter.number);
    setContextMenu({
      mouseX: window.innerWidth / 2 - 100,
      mouseY: window.innerHeight / 2 - 50,
      chapter,
      chapterId,
      isRead: chapter.read || false,
    });
  };

  const handleTouchStart = (chapter: any) => {
    const timer = window.setTimeout(() => handleLongPress(chapter), 500);
    setLongPressTimer(timer);
  };

  const handleTouchEnd = () => {
    if (longPressTimer !== null) {
      window.clearTimeout(longPressTimer);
      setLongPressTimer(null);
    }
  };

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
      <Grid container spacing={4} alignItems="flex-start">
        <Grid item xs={12} sm={4} md={3}>
          <DetailsCover
            cover={cover}
            title={title}
            chapters={chapters}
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
          />
        </Grid>

        <Grid item xs={12} sm={8} md={9}>
          <DetailsHeader
            title={title}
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
          />
        </Grid>
      </Grid>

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
