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
}

export function DetailsChapters({
  chapters = [],
  sortedChapters,
  extensionId,
  id,
  comicId,
  sourceLink,
  comicTitle,
  isInLibrary = false,
  onChapterClick,
  onAddClick,
  onRemoveFromLibrary,
  isChapterDownloaded,
  onDownloadDeleted,
  sortOrder,
  toggleSort,
  onContextMenu,
  onTouchStart,
  onTouchEnd,
  formatTimeAgo,
}: DetailsChaptersProps) {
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
        sx={{
          bgcolor: 'transparent',
          borderRadius: 2,
        }}
      >
        <List disablePadding>
          {sortedChapters.map((chapter: any) => {
            const chapterId = String(chapter.id || chapter.number);
            const isRead = chapter.read || false;

            return (
              <Box
                key={chapterId}
                onContextMenu={(e) => onContextMenu?.(e, chapter)}
                onTouchStart={() => onTouchStart?.(chapter)}
                onTouchEnd={onTouchEnd}
                onTouchMove={onTouchEnd}
                sx={{
                  mb: 1,
                  borderRadius: 1,
                  bgcolor: isRead ? 'rgba(255, 255, 255, 0.03)' : 'transparent',
                  borderLeft: isRead ? `3px solid text.disabled` : '3px solid transparent',
                  opacity: isRead ? 0.6 : 1,
                  transition: 'all 0.2s',
                  '&:hover': {
                    bgcolor: 'action.hover',
                  },
                }}
              >
                <ListItem
                  disablePadding
                  secondaryAction={
                    <Box sx={{ display: 'flex', gap: 1, alignItems: 'center' }}>
                      <IconButton
                        size="small"
                        onClick={(e) => {
                          e.stopPropagation();
                          isInLibrary ? onRemoveFromLibrary?.() : onAddClick?.(e as any);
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
                      <ChapterDownloadButton
                        chapter={chapter}
                        extensionId={extensionId}
                        id={id}
                        comicId={comicId}
                        sourceLink={sourceLink}
                        comicTitle={comicTitle}
                        downloaded={isChapterDownloaded(chapter)}
                        onDownloaded={() => {
                          // Snackbar handled by parent
                        }}
                        onError={() => {
                          // Error handled by parent
                        }}
                        onDeleted={onDownloadDeleted}
                      />
                    </Box>
                  }
                >
                  <ListItemButton
                    disabled={!!chapter.is_locked}
                    onClick={() => { if (!chapter.is_locked) onChapterClick?.(chapter); }}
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
          })}
        </List>
      </Paper>
    </Box>
  );
}
