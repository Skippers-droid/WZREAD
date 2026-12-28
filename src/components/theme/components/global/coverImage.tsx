import { useState, type ReactNode } from 'react';
import { Box, Typography } from '@mui/material';

interface CoverImageProps {
  src?: string | null;
  title?: string | null;
  height?: number | string;
  radius?: number;
  sx?: object;
}

export function CoverImage({ src, title, height = 280, radius = 0, sx }: CoverImageProps): ReactNode {
  const [failed, setFailed] = useState(false);
  const initials = (title ?? '')
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((word) => word[0]?.toUpperCase() ?? '')
    .join('');

  if (!src || failed) {
    return (
      <Box
        sx={{
          width: '100%',
          height,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          bgcolor: 'rgba(255,255,255,0.05)',
          borderRadius: radius,
          overflow: 'hidden',
          p: 1,
        }}
      >
        <Typography
          variant="body2"
          color="text.disabled"
          sx={{
            textAlign: 'center',
            wordBreak: 'break-word',
            overflow: 'hidden',
            display: '-webkit-box',
            WebkitLineClamp: 3,
            WebkitBoxOrient: 'vertical',
          }}
        >
          {initials || 'No Cover'}
        </Typography>
      </Box>
    );
  }

  return (
    <Box
      component="img"
      src={src}
      alt={title || 'Cover'}
      referrerPolicy="no-referrer"
      loading="lazy"
      onError={() => setFailed(true)}
      sx={{
        width: '100%',
        height,
        objectFit: 'cover',
        display: 'block',
        borderRadius: radius,
        ...sx,
      }}
    />
  );
}
