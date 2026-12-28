import { Box, CardActionArea, Typography } from '@mui/material';
import { PyrenzCard } from '../pyrenzCard';
import { CoverImage } from './coverImage';

export function ComicCard({ comic, onClick, height = 200, fontSize = '0.9rem' }: { comic: any; onClick: () => void; height?: number; fontSize?: string }) {
  return (
    <PyrenzCard
      sx={{
        p: 0,
        overflow: 'hidden',
        cursor: 'pointer',
        display: 'flex',
        flexDirection: 'column',
        position: 'relative',
        transition: 'transform 0.3s cubic-bezier(0.4, 0, 0.2, 1), box-shadow 0.3s cubic-bezier(0.4, 0, 0.2, 1)',
        borderRadius: 2,
        '&:hover': {
          transform: 'scale(1.02)',
          boxShadow: '0 8px 32px rgba(0,0,0,0.4)',
        }
      }}
      onClick={onClick}
    >
      <CardActionArea sx={{ display: 'flex', flexDirection: 'column', alignItems: 'stretch', height: '100%' }}>
        <CoverImage src={comic.cover} title={comic.title} height={height} radius={2} />
        <Box
          sx={{
            position: 'absolute',
            bottom: 0,
            left: 0,
            right: 0,
            p: 1,
            background: 'linear-gradient(to top, rgba(0,0,0,0.7) 0%, transparent 100%)',
            borderBottomLeftRadius: 2,
            borderBottomRightRadius: 2,
          }}
        >
          <Typography
            variant="body2"
            noWrap
            sx={{
              color: '#ffffff',
              fontWeight: 'medium',
              fontSize: fontSize,
              textShadow: '0 1px 4px rgba(0,0,0,0.5)',
            }}
          >
            {comic.title}
          </Typography>
        </Box>
      </CardActionArea>
    </PyrenzCard>
  );
}
