import { Box, Typography } from '@mui/material';
import { CoverImage } from './coverImage';

function latestChapterText(comic: any): string | null {
  const raw =
    comic?.latest_chapter ??
    comic?.latestChapter ??
    comic?.latest_chapter_number ??
    null;
  if (raw === null || raw === undefined || raw === '') return null;
  return `Chapter ${raw}`;
}

interface ComicCardProps {
  comic: any;
  onClick: () => void;
  subtitle?: string | null;
}

export function ComicCard({ comic, onClick, subtitle }: ComicCardProps) {
  const chapter = subtitle !== undefined ? subtitle : latestChapterText(comic);
  return (
    <Box
      data-ui="comic.card"
      onClick={onClick}
      role="button"
      tabIndex={0}
      onKeyDown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          onClick();
        }
      }}
      sx={{
        width: '100%',
        minWidth: 0,
        display: 'flex',
        flexDirection: 'column',
        cursor: 'pointer',
        outline: 'none',
        transition: 'transform 180ms ease',
        '&:hover': { transform: 'translateY(-4px)' },
        '&:hover .comic-cover': {
          transform: 'scale(1.025)',
          boxShadow: '0 14px 28px rgba(0,0,0,0.28)',
        },
      }}
    >
      <Box
        className="comic-cover"
        sx={{
          aspectRatio: '2 / 3',
          width: '100%',
          borderRadius: '12px',
          overflow: 'hidden',
          bgcolor: 'action.hover',
          transition: 'transform 180ms ease, box-shadow 180ms ease',
        }}
      >
        <CoverImage src={comic.cover} title={comic.title} height="100%" radius={0} />
      </Box>
      <Typography
        variant="body2"
        sx={{
          mt: 1,
          color: 'text.primary',
          fontWeight: 600,
          fontSize: '0.875rem',
          lineHeight: 1.25,
          display: '-webkit-box',
          WebkitLineClamp: 2,
          WebkitBoxOrient: 'vertical',
          overflow: 'hidden',
        }}
      >
        {comic.title || comic.comic_title || 'Untitled'}
      </Typography>
      {chapter ? (
        <Typography
          variant="caption"
          noWrap
          sx={{ color: 'text.secondary', mt: 0.25 }}
        >
          {chapter}
        </Typography>
      ) : null}
    </Box>
  );
}