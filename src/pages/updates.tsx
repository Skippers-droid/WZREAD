import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import {
  Box,
  CssBaseline,
  Container,
  Typography,
  CircularProgress,
  Card,
  CardActionArea,
  CardMedia,
  Chip,
  useTheme,
  Tabs,
  Tab,
} from '@mui/material';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { listen } from '@tauri-apps/api/event';
import { fetchLatestUpdates, fetchTrackedComics } from '~/components';

function statusColor(status: string | null | undefined): 'success' | 'warning' | 'default' {
  if (status === 'Ongoing') return 'success';
  if (status === 'Hiatus') return 'warning';
  return 'default';
}

function daysUntil(dateStr: string | null | undefined): number | null {
  if (!dateStr) return null;
  const target = new Date(dateStr + 'T00:00:00');
  if (isNaN(target.getTime())) return null;
  const now = new Date();
  now.setHours(0, 0, 0, 0);
  return Math.round((target.getTime() - now.getTime()) / 86400000);
}

function UpdatesList({ items, navigate }: { items: any[]; navigate: (path: string) => void }) {
  const theme = useTheme();
  if (items.length === 0) {
    return (
      <Typography variant="body1" sx={{ color: theme.palette.text.secondary, textAlign: 'center', py: 4 }}>
        No comics found.
      </Typography>
    );
  }
  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.5 }}>
      {items.map((comic: any) => {
        const until = daysUntil(comic.next_check_at);
        return (
          <Card
            key={comic.id}
            sx={{ border: `1px solid ${theme.palette.divider}` }}
            onClick={() => navigate(`/details/${comic.extension_id}/${comic.ext_id}`)}
          >
            <CardActionArea sx={{ display: 'flex', alignItems: 'stretch', justifyContent: 'flex-start' }}>
              {comic.cover ? (
                <CardMedia
                  component="img"
                  image={comic.cover}
                  referrerPolicy="no-referrer"
                  alt={comic.title}
                  sx={{ width: 64, height: '100%', minHeight: 88, alignSelf: 'stretch', objectFit: 'cover', flexShrink: 0 }}
                />
              ) : (
                <Box sx={{ width: 64, height: '100%', minHeight: 88, alignSelf: 'stretch', flexShrink: 0 }} />
              )}
              <Box sx={{ p: 1.5, display: 'flex', flexDirection: 'column', gap: 0.5, minWidth: 0 }}>
                <Typography variant="subtitle1" noWrap sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
                  {comic.title}
                </Typography>
                <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap', alignItems: 'center' }}>
                  <Chip label={comic.status || 'Unknown'} size="small" color={statusColor(comic.status)} />
                  {comic.latest_chapter != null && (
                    <Chip label={`Ch. ${comic.latest_chapter}`} size="small" variant="outlined" />
                  )}
                </Box>
                <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                  {comic.latest_chapter_date
                    ? `Latest chapter ${comic.latest_chapter_date}`
                    : comic.published_date
                      ? `Published ${comic.published_date}`
                      : 'No date yet'}
                  {until != null && comic.status !== 'Completed'
                    ? until > 0
                      ? ` • Next check in ${until}d`
                      : ' • Recheck due'
                    : ''}
                </Typography>
              </Box>
            </CardActionArea>
          </Card>
        );
      })}
    </Box>
  );
}

export function Updates() {
  const theme = useTheme();
  const navigate = useNavigate();
  const queryClient = useQueryClient();

  const [tab, setTab] = useState(0);

  const { data: latestUpdates, isLoading: latestLoading, error: latestError } = useQuery({
    queryKey: ['latestUpdates'],
    queryFn: () => fetchLatestUpdates(),
    staleTime: 30 * 1000,
    enabled: tab === 0,
  });

  const { data: trackingUpdates, isLoading: trackingLoading, error: trackingError } = useQuery({
    queryKey: ['trackingUpdates'],
    queryFn: () => fetchTrackedComics(),
    staleTime: 30 * 1000,
    enabled: tab === 1,
  });

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    listen<any>('app:event', (event) => {
      const message = event.payload;
      if (message?.jsonrpc === '2.0' && message.method === 'comic_updated') {
        queryClient.invalidateQueries({ queryKey: ['latestUpdates'] });
        queryClient.invalidateQueries({ queryKey: ['trackingUpdates'] });
      }
    })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [queryClient]);

  const latestItems: any[] = (latestUpdates || []).filter((c: any) => c);
  const trackingItems: any[] = (trackingUpdates || []).filter((c: any) => c);

  const isLoading = tab === 0 ? latestLoading : trackingLoading;
  const error = tab === 0 ? latestError : trackingError;

  if (isLoading) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', minHeight: '100vh' }}>
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    );
  }

  if (error) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', minHeight: '100vh' }}>
        <Typography color="error">Error loading updates: {(error as Error)?.message || String(error)}</Typography>
      </Box>
    );
  }

  return (
    <Box sx={{ display: 'flex', minHeight: '100vh' }}>
      <CssBaseline />
      <Box component="main" sx={{ flexGrow: 1, p: 3 }}>
        <Container maxWidth="lg">
          <Tabs
            value={tab}
            onChange={(_, newTab) => setTab(newTab)}
            variant="fullWidth"
            sx={{ mb: 3 }}
          >
            <Tab value={0} label="Latest" />
            <Tab value={1} label="Tracking" />
          </Tabs>

          {tab === 0 ? (
            <UpdatesList items={latestItems} navigate={navigate} />
          ) : (
            <UpdatesList items={trackingItems} navigate={navigate} />
          )}
        </Container>
      </Box>
    </Box>
  );
}
