import { memo, useRef } from 'react';
import {
  Box,
  Typography,
  Chip,
  Button,
  Paper,
  List,
  ListItem,
  ListItemText,
  ListItemButton,
  IconButton,
} from '@mui/material';
import BookmarkIcon from '@mui/icons-material/Bookmark';
import BookmarkBorderIcon from '@mui/icons-material/BookmarkBorder';
import { ChapterDownloadButton } from './chapterDownloadButton';

export interface DetailsChaptersProps {
  chapters?: any[];
  sortedChapters: any[];
  extensionId?: string;
  id?: string;
  comicId?: number;
  sourceLink?: string;
  comicTitle: string;
  isInLibrary?: boolean;
  onChapterClick?: (chapter: any) => void;
  onAddClick?: (event: React.MouseEvent<HTMLElement>) => void;
  onRemoveFromLibrary?: () => void;
  isChapterDownloaded: (chapter: any) => boolean;
  onDownloadDeleted: () => void;
  sortOrder: 'newest' | 'oldest';
  toggleSort: () => void;
  onContextMenu?: (event: React.MouseEvent, chapter: any) => void;
  onTouchStart?: (chapter: any) => void;
  onTouchEnd?: () => void;
  formatTimeAgo: (dateString: string) => string;
  selectionMode?: boolean;
  selectedChapterIds?: Set<string>;
  onToggleSelect?: (chapter: any) => void;
  hideFavorite?: boolean;
}

interface ChapterRowProps {
  chapter: any;
  chapterId: string;
  isRead: boolean;
  isSelected: boolean;
  selectionMode: boolean;
  hideFavorite: boolean;
  isInLibrary: boolean;
  isDownloaded: boolean;
  formatTimeAgo: (dateString: string) => string;
  handlersRef: React.MutableRefObject<DetailsChaptersProps>;
  extensionId?: string;
  id?: string;
  comicId?: number;
  sourceLink?: string;
  comicTitle: string;
}

const ChapterRow = memo(
  function ChapterRow({
    chapter,
    isRead,
    isSelected,
    selectionMode,
    hideFavorite,
    isInLibrary,
    isDownloaded,
    formatTimeAgo,
    handlersRef,
    extensionId,
    id,
    comicId,
    sourceLink,
    comicTitle,
  }: ChapterRowProps) {
    const h = () => handlersRef.current;
    return (
      <Box
        data-chapter-seq={chapter.id || chapter.number}
        onContextMenu={(e) => {
          if (!selectionMode) h().onContextMenu?.(e, chapter);
        }}
        onTouchStart={() => h().onTouchStart?.(chapter)}
        onTouchEnd={() => h().onTouchEnd?.()}
        onTouchMove={() => h().onTouchEnd?.()}
        onMouseDown={() => h().onTouchStart?.(chapter)}
        onMouseUp={() => h().onTouchEnd?.()}
        onMouseLeave={() => h().onTouchEnd?.()}
        sx={{
          mb: 1,
          borderRadius: 1,
          bgcolor: isSelected
            ? 'rgba(255, 255, 255, 0.10)'
            : isRead
              ? 'rgba(255, 255, 255, 0.03)'
              : 'transparent',
          borderLeft: isSelected
            ? '3px solid #fff'
            : isRead
              ? '3px solid text.disabled'
              : '3px solid transparent',
          opacity: isRead && !isSelected ? 0.6 : 1,
          transition: 'background-color 0.15s',
          '&:hover': {
            bgcolor: selectionMode ? 'rgba(255, 255, 255, 0.08)' : 'action.hover',
          },
        }}
      >
        <ListItem
          disablePadding
          secondaryAction={
            <Box sx={{ display: 'flex', gap: 1, alignItems: 'center' }}>
              {!hideFavorite && (
                <IconButton
                  size="small"
                  onClick={(e) => {
                    e.stopPropagation();
                    if (isInLibrary) h().onRemoveFromLibrary?.();
                    else h().onAddClick?.(e as any);
                  }}
                  sx={{ color: isInLibrary ? 'success.main' : 'text.secondary' }}
                  title={isInLibrary ? 'Remove from Library' : 'Add to Library'}
                >
                  {isInLibrary ? (
                    <BookmarkIcon fontSize="small" />
                  ) : (
                    <BookmarkBorderIcon fontSize="small" />
                  )}
                </IconButton>
              )}
              <ChapterDownloadButton
                chapter={chapter}
                extensionId={extensionId}
                id={id}
                comicId={comicId}
                sourceLink={sourceLink}
                comicTitle={comicTitle}
                downloaded={isDownloaded}
                onDownloaded={() => {}}
                onError={() => {}}
                onDeleted={() => h().onDownloadDeleted?.()}
              />
            </Box>
          }
        >
          <ListItemButton
            disabled={!!chapter.is_locked && !selectionMode}
            onClick={() => {
              if (selectionMode) h().onToggleSelect?.(chapter);
              else if (!chapter.is_locked) h().onChapterClick?.(chapter);
            }}
            sx={{
              py: 1.5,
              px: 2,
              pr: 7,
              borderRadius: 1,
            }}
          >
            <ListItemText
              primary={
                <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                  <Typography
                    component="span"
                    sx={{
                      fontWeight: 'medium',
                      color: isRead ? 'text.disabled' : 'text.primary',
                      fontSize: '0.95rem',
                    }}
                  >
                    {chapter.title || `Chapter ${chapter.number}`}
                  </Typography>
                  {chapter.is_locked && (
                    <Chip
                      label="Locked"
                      size="small"
                      sx={{
                        height: 18,
                        fontSize: '0.6rem',
                        bgcolor: 'action.hover',
                        color: 'text.secondary',
                      }}
                    />
                  )}
                  {isRead && (
                    <Chip
                      label="Read"
                      size="small"
                      sx={{
                        height: 18,
                        fontSize: '0.6rem',
                        bgcolor: 'text.disabled',
                        color: 'background.default',
                      }}
                    />
                  )}
                </Box>
              }
              secondary={chapter.date ? formatTimeAgo(chapter.date) : ''}
              secondaryTypographyProps={{
                color: 'text.secondary',
                fontSize: '0.8rem',
              }}
            />
          </ListItemButton>
        </ListItem>
      </Box>
    );
  },
  (prev, next) =>
    prev.chapterId === next.chapterId &&
    prev.isRead === next.isRead &&
    prev.isSelected === next.isSelected &&
    prev.selectionMode === next.selectionMode &&
    prev.hideFavorite === next.hideFavorite &&
    prev.isInLibrary === next.isInLibrary &&
    prev.isDownloaded === next.isDownloaded &&
    prev.chapter.title === next.chapter.title &&
    prev.chapter.is_locked === next.chapter.is_locked &&
    prev.chapter.date === next.chapter.date &&
    prev.formatTimeAgo === next.formatTimeAgo &&
    prev.extensionId === next.extensionId &&
    prev.id === next.id &&
    prev.comicId === next.comicId &&
    prev.sourceLink === next.sourceLink &&
    prev.comicTitle === next.comicTitle,
);

export function DetailsChapters(props: DetailsChaptersProps) {
  const {
    chapters = [],
    sortedChapters,
    isInLibrary = false,
    isChapterDownloaded,
    sortOrder,
    toggleSort,
    selectionMode = false,
    selectedChapterIds,
    formatTimeAgo,
    hideFavorite = false,
  } = props;

  const handlersRef = useRef(props);
  handlersRef.current = props;

  return (
    <Box>
      <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 2 }}>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <Typography variant="h6" sx={{ color: 'text.primary', fontWeight: 'bold', fontSize: '1.1rem' }}>
            Chapters
          </Typography>
          <Chip
            label={chapters.length || 0}
            size="small"
            sx={{
              bgcolor: 'action.hover',
              color: 'text.secondary',
              fontSize: '0.75rem',
              height: 24,
            }}
          />
        </Box>

        <Button
          size="small"
          endIcon={<Box component="span">{sortOrder === 'newest' ? '▼' : '▲'}</Box>}
          onClick={toggleSort}
          sx={{
            color: 'text.secondary',
            textTransform: 'none',
            fontSize: '0.85rem',
            '&:hover': {
              color: 'text.primary',
            },
          }}
        >
          {sortOrder === 'newest' ? 'Newest' : 'Oldest'}
        </Button>
      </Box>

      <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block', mb: 1, fontSize: '0.7rem' }}>
        Right-click or long press on a chapter for options
      </Typography>

      <Paper
        elevation={0}
        data-chapter-list="true"
        sx={{
          bgcolor: 'transparent',
          borderRadius: 2,
        }}
      >
        <List disablePadding>
          {sortedChapters.map((chapter: any) => {
            const chapterId = String(chapter.id || chapter.number);
            const isRead = chapter.read || false;
            const isSelected = Boolean(
              selectedChapterIds?.has(chapterId) || selectedChapterIds?.has(String(chapter.number)),
            );
            return (
              <ChapterRow
                key={chapterId}
                chapter={chapter}
                chapterId={chapterId}
                isRead={isRead}
                isSelected={isSelected}
                selectionMode={selectionMode}
                hideFavorite={hideFavorite}
                isInLibrary={isInLibrary}
                isDownloaded={isChapterDownloaded(chapter)}
                formatTimeAgo={formatTimeAgo}
                handlersRef={handlersRef}
                extensionId={props.extensionId}
                id={props.id}
                comicId={props.comicId}
                sourceLink={props.sourceLink}
                comicTitle={props.comicTitle}
              />
            );
          })}
        </List>
      </Paper>
    </Box>
  );
}
