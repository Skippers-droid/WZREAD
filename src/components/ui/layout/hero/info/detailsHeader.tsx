import {
  Box,
  Typography,
  Chip,
  useTheme,
} from '@mui/material';

export interface DetailsHeaderProps {
  title: string;
  hideTitle?: boolean;
  altTitle?: string;
  genres?: string[];
  description?: string;
  isInLibrary?: boolean;
  showFullDescription: boolean;
  toggleDescription: () => void;
  truncatedDescription: string;
}

const MAX_VISIBLE_GENRES = 5;

export function DetailsHeader({
  title,
  hideTitle = false,
  altTitle,
  genres = [],
  description,
  isInLibrary = false,
  showFullDescription,
  toggleDescription,
  truncatedDescription,
}: DetailsHeaderProps) {
  const theme = useTheme();
  return (
    <Box>
      {!hideTitle && (
      <Box sx={{ mb: 1 }}>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 2, flexWrap: 'wrap', mb: 0.5 }}>
          <Typography
            variant="h3"
            sx={{
              color: 'text.primary',
              fontWeight: 'bold',
              fontSize: { xs: '1.75rem', md: '2.5rem' },
            }}
          >
            {title}
          </Typography>
          {isInLibrary && (
            <Chip
              label="In Library"
              size="small"
              sx={{
                bgcolor: 'success.main',
                color: 'success.main',
                fontSize: '0.7rem',
                height: 24,
                fontWeight: 'medium',
              }}
            />
          )}
        </Box>

        {altTitle && (
          <Typography
            variant="body1"
            sx={{
              color: 'text.secondary',
              mb: 2,
              fontStyle: 'italic',
            }}
          >
            {altTitle}
          </Typography>
        )}
      </Box>
      )}

      {genres.length > 0 && (
        <Box sx={{ mb: 2 }}>
          <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 1 }}>
            {genres.slice(0, MAX_VISIBLE_GENRES).map((genre: string, index: number) => (
              <Chip
                key={index}
                label={genre}
                size="small"
                sx={{
                  color: 'text.primary',
                  bgcolor: theme.palette.glass.main,
                  backdropFilter: 'blur(12px) saturate(140%)',
                  border: '1px solid',
                  borderColor: 'divider',
                  borderRadius: 1.5,
                  fontSize: '0.85rem',
                  '&:hover': {
                    bgcolor: 'action.hover',
                  },
                }}
              />
            ))}
            {genres.length > MAX_VISIBLE_GENRES && (
              <Chip
                label={`+${genres.length - MAX_VISIBLE_GENRES}`}
                size="small"
                sx={{
                  color: 'text.secondary',
                  bgcolor: 'action.hover',
                  borderRadius: 1.5,
                  fontSize: '0.85rem',
                }}
              />
            )}
          </Box>
        </Box>
      )}

      <Box sx={{ mb: 4 }}>
        <Typography
          variant="overline"
          sx={{
            color: 'text.secondary',
            letterSpacing: 2,
            fontSize: '0.75rem',
            fontWeight: 'bold',
            mb: 1,
            display: 'block',
          }}
        >
          SYNOPSIS
        </Typography>

        <Typography
          variant="body1"
          sx={{
            color: 'text.primary',
            lineHeight: 1.8,
            fontSize: '0.95rem',
          }}
        >
          {showFullDescription ? description : truncatedDescription}
        </Typography>

        {description && description.length > 300 && (
          <Typography
            variant="body2"
            sx={{
              color: 'primary.main',
              mt: 1,
              cursor: 'pointer',
              '&:hover': { textDecoration: 'underline' },
            }}
            onClick={toggleDescription}
          >
            {showFullDescription ? 'See less' : 'See more'}
          </Typography>
        )}
      </Box>
    </Box>
  );
}
