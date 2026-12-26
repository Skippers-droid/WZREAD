import { Box, SxProps, Theme } from '@mui/material';

export function SkeletonCard({ height = 350, sx }: { height?: number; sx?: SxProps<Theme> } = {}) {
  return (
    <Box
      className="shimmer"
      sx={{
        flexShrink: 0,
        width: { xs: 140, sm: 160, md: 180 },
        height,
        borderRadius: 2,
        overflow: 'hidden',
        opacity: 0.7,
        bgcolor: 'action.hover',
        display: 'flex',
        flexDirection: 'column',
        ...sx,
      }}
    >
      <Box
        sx={{
          width: '100%',
          height: '100%',
          bgcolor: 'action.selected',
          borderRadius: 2,
        }}
      />
    </Box>
  );
}