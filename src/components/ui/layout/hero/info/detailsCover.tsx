import {
  Box,
  Typography,
  Button,
  Menu,
  MenuItem,
} from '@mui/material';
import BookmarkIcon from '@mui/icons-material/Bookmark';
import BookmarkBorderIcon from '@mui/icons-material/BookmarkBorder';

export interface DetailsCoverProps {
  cover?: string;
  title: string;
  chapters?: any[];
  isInLibrary?: boolean;
  isSaving?: boolean;
  isTracking?: boolean;
  tags?: any[];
  onReadFirst?: () => void;
  onAddClick?: (event: React.MouseEvent<HTMLElement>) => void;
  onRemoveFromLibrary?: () => void;
  onOpenTracking?: () => void;
  tagMenuAnchor: null | HTMLElement;
  setTagMenuAnchor: (val: null | HTMLElement) => void;
  handleTagSelect: (tag: any) => void;
  onOpenPreview?: () => void;
}

export function DetailsCover({
  cover,
  title,
  chapters = [],
  isInLibrary = false,
  isSaving = false,
  isTracking = false,
  tags = [],
  onReadFirst,
  onAddClick,
  onRemoveFromLibrary,
  onOpenTracking,
  tagMenuAnchor,
  setTagMenuAnchor,
  handleTagSelect,
  onOpenPreview,
}: DetailsCoverProps) {
  const hasChapters = chapters && chapters.length > 0;

  return (
    <Box sx={{ position: 'sticky', top: 24 }}>
      {cover ? (
        <Box
          component="img"
          src={cover}
          referrerPolicy="no-referrer"
          alt={title}
          onClick={() => onOpenPreview?.()}
          sx={{
            width: '100%',
            height: 'auto',
            aspectRatio: '2/3',
            objectFit: 'cover',
            display: 'block',
            mb: 2,
            cursor: 'pointer',
          }}
        />
      ) : (
        <Box
          sx={{
            width: '100%',
            aspectRatio: '2/3',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            bgcolor: 'action.hover',
            borderRadius: 2,
            border: `1px dashed divider`,
            mb: 2,
          }}
        >
          <Typography variant="body1" color="text.disabled">
            No Cover Available
          </Typography>
        </Box>
      )}

      <Box sx={{ display: 'flex', gap: 1, flexDirection: 'column' }}>
        <Button
          fullWidth
          variant="outlined"
          color="primary"
          onClick={onReadFirst}
          disabled={!hasChapters}
          sx={{
            py: 1.2,
            borderRadius: 2,
            fontWeight: 'bold',
            fontSize: '1rem',
            flex: 1,
          }}
        >
          Read First
        </Button>

        {isInLibrary ? (
          <Button
            fullWidth
            variant="outlined"
            color="error"
            startIcon={<BookmarkIcon />}
            onClick={onRemoveFromLibrary}
            sx={{
              py: 1.2,
              borderRadius: 2,
              fontWeight: 'medium',
              fontSize: '0.95rem',
              flex: 1,
            }}
          >
            Remove from Library
          </Button>
        ) : (
          <Button
            fullWidth
            variant="outlined"
            color="primary"
            startIcon={<BookmarkBorderIcon />}
            onClick={onAddClick}
            disabled={isSaving}
            sx={{
              py: 1.2,
              borderRadius: 2,
              fontWeight: 'medium',
              fontSize: '0.95rem',
              flex: 1,
            }}
          >
            {isSaving ? 'Saving...' : 'Add to Library'}
          </Button>
        )}

        <Menu
          anchorEl={tagMenuAnchor}
          open={!!tagMenuAnchor}
          onClose={() => setTagMenuAnchor(null)}
        >
          {tags.map((tag: any) => (
            <MenuItem
              key={tag.id}
              onClick={() => handleTagSelect(tag)}
            >
              {tag.name}
            </MenuItem>
          ))}
        </Menu>

        <Button
          fullWidth
          variant="outlined"
          color={isTracking ? 'success' : 'primary'}
          startIcon={isTracking ? <BookmarkIcon /> : <BookmarkBorderIcon />}
          onClick={() => onOpenTracking?.()}
          disabled={isSaving}
          sx={{
            py: 1.2,
            borderRadius: 2,
            fontWeight: 'medium',
            fontSize: '0.95rem',
            flex: 1,
            mt: 0.5,
          }}
        >
          {isSaving ? 'Saving...' : isTracking ? 'Tracking' : 'Track'}
        </Button>
      </Box>

      {isInLibrary && (
        <Typography
          variant="caption"
          sx={{
            display: 'block',
            textAlign: 'center',
            color: 'success.main',
            mt: 1,
            fontSize: '0.7rem',
          }}
        >
          ✓ In your library
        </Typography>
      )}
    </Box>
  );
}
