import { Box, Paper, Typography, useTheme, CircularProgress, Avatar } from '@mui/material';
import { Link } from 'react-router-dom';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect } from 'react';
import BarChartIcon from '@mui/icons-material/BarChart';
import { fetchStatistics } from '~/components';
import { subscribeAppEvents } from '~/components/service/hooks/events/useAppEvents';

function formatDuration(seconds: number): string {
  const s = Math.max(0, Math.round(seconds || 0));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

export function Statistics() {
  const theme = useTheme();
  const queryClient = useQueryClient();
  const { data, isLoading } = useQuery({
    queryKey: ['statistics'],
    queryFn: fetchStatistics,
  });

  useEffect(() => {
    return subscribeAppEvents((type) => {
      if (type === 'reading_history' || type === 'library.updated') {
        void queryClient.invalidateQueries({ queryKey: ['statistics'] });
      }
    });
  }, [queryClient]);

  const stats = data ?? {};
  const cards: { label: string; value: number | string }[] = [
    { label: 'Chapters read', value: stats.total_chapters_read ?? 0 },
    { label: 'Titles read', value: stats.unique_comics ?? 0 },
    { label: 'In library', value: stats.total_comics ?? 0 },
    { label: 'Library chapters', value: stats.total_library_chapters ?? 0 },
    { label: 'Downloaded', value: stats.total_downloads ?? 0 },
    { label: 'Tracked', value: stats.total_tracked ?? 0 },
    { label: 'Read time', value: formatDuration(stats.total_read_seconds ?? 0) },
  ];

  return (
    <Box
      data-ui="page.statistics"
      sx={{
        minHeight: '100%',
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        px: { xs: 2, sm: 3 },
        py: { xs: 3, sm: 4 },
      }}
    >
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, justifyContent: 'center', mb: 3 }}>
        <BarChartIcon sx={{ color: theme.palette.text.primary }} />
        <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
          Statistics
        </Typography>
      </Box>

      {isLoading ? (
        <Box sx={{ display: 'flex', justifyContent: 'center', py: 8 }}>
          <CircularProgress />
        </Box>
      ) : (
        <Box sx={{ width: '100%', maxWidth: 720, display: 'flex', flexDirection: 'column', gap: 3 }}>
          <Paper
            elevation={0}
            sx={{
              p: { xs: 2, sm: 3 },
              textAlign: 'center',
              bgcolor: theme.palette.glass.main,
              backdropFilter: 'blur(18px) saturate(140%)',
              borderRadius: 2,
              border: `1px solid ${theme.palette.divider}`,
            }}
          >
            <Typography variant="h6" sx={{ color: theme.palette.text.primary, mb: 1 }}>
              Library overview
            </Typography>
            <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 2 }}>
              Reading, library, download, tracking, and read-time totals in one place.
            </Typography>
            <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr 1fr', sm: '1fr 1fr 1fr' }, gap: 1.5 }}>
              {cards.map((card) => (
                <Paper key={card.label} elevation={0} sx={{ p: 2, textAlign: 'center', border: `1px solid ${theme.palette.divider}` }}>
                  <Typography variant="h5" sx={{ color: theme.palette.primary.main, fontWeight: 'bold' }}>
                    {card.value}
                  </Typography>
                  <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mt: 0.5 }}>
                    {card.label}
                  </Typography>
                </Paper>
              ))}
            </Box>
          </Paper>

          <Paper
            elevation={0}
            sx={{
              p: { xs: 2, sm: 3 },
              bgcolor: theme.palette.glass.main,
              backdropFilter: 'blur(18px) saturate(140%)',
              borderRadius: 2,
              border: `1px solid ${theme.palette.divider}`,
            }}
          >
            <Typography variant="h6" sx={{ color: theme.palette.text.primary, mb: 2, textAlign: 'center' }}>
              Most read
            </Typography>
            {(stats.top_comics ?? []).length === 0 ? (
              <Typography variant="body2" sx={{ color: theme.palette.text.secondary, textAlign: 'center', py: 2 }}>
                Read a chapter to fill this list
              </Typography>
            ) : (
              <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1 }}>
                {(stats.top_comics ?? []).map((comic: any, index: number) => (
                  <Box
                    key={`${comic.extension_id}:${comic.ext_id}`}
                    component={Link}
                    to={`/details/${comic.extension_id}/${comic.ext_id}`}
                    sx={{
                      display: 'flex',
                      alignItems: 'center',
                      gap: 2,
                      textDecoration: 'none',
                      borderRadius: 1,
                      px: 1,
                      py: 0.75,
                      '&:hover': { bgcolor: theme.palette.action.hover },
                    }}
                  >
                    <Typography sx={{ width: 24, textAlign: 'center', color: theme.palette.primary.main, fontWeight: 'bold' }}>
                      {index + 1}
                    </Typography>
                    <Avatar
                      variant="rounded"
                      src={comic.cover || undefined}
                      sx={{ width: 36, height: 52, bgcolor: 'rgba(255,255,255,0.05)' }}
                    />
                    <Box sx={{ flex: 1, minWidth: 0 }}>
                      <Typography sx={{ color: theme.palette.text.primary, fontWeight: 600, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {comic.title || 'Untitled'}
                      </Typography>
                      <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                        {comic.chapters} chapter(s) read
                      </Typography>
                    </Box>
                  </Box>
                ))}
              </Box>
            )}
          </Paper>
        </Box>
      )}
    </Box>
  );
}
