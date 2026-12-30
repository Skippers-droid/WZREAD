import { useState, useEffect, useRef } from 'react';
import { useNavigate } from 'react-router-dom';
import {
  Box,
  CssBaseline,
  Container,
  Typography,
  CircularProgress,
  List,
  ListItem,
  ListItemButton,
  ListItemAvatar,
  Avatar,
  ListItemText,
  Paper,
  useTheme,
  Button,
  Alert,
  IconButton,
  TextField,
  InputAdornment,
  Tooltip,
} from '@mui/material';
import ArrowForwardIcon from '@mui/icons-material/ArrowForward';
import HistoryIcon from '@mui/icons-material/History';
import DeleteIcon from '@mui/icons-material/Delete';
import SearchIcon from '@mui/icons-material/Search';
import DeleteSweepIcon from '@mui/icons-material/DeleteSweep';
import { fetchComics, getReadingHistory, deleteReadingHistory, deleteAllReadingHistory } from '~/components';
import { useQuery } from '@tanstack/react-query';

interface HistoryItem {
  extension_id: string;
  id: string;
  chapter_number: number;
  chapter_slug: string;
  title: string;
  page_number: number;
  read_at: string;
  comic_title: string;
  cover: string;
}

export function History() {
  const theme = useTheme();
  const navigate = useNavigate();
  const [historyItems, setHistoryItems] = useState<HistoryItem[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState('');
  const [deletingAll, setDeletingAll] = useState(false);
  const rawHistoryRef = useRef<any[] | null>(null);

  const filteredItems = historyItems.filter((item) => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return true;
    return (
      item.comic_title.toLowerCase().includes(q) ||
      item.title.toLowerCase().includes(q) ||
      item.id.toLowerCase().includes(q)
    );
  });

  const handleDeleteAllHistory = async () => {
    if (historyItems.length === 0) return;
    if (!confirm('Delete all reading history? This cannot be undone.')) return;
    try {
      setDeletingAll(true);
      await deleteAllReadingHistory();
      setHistoryItems([]);
      setSearchQuery('');
    } catch (err) {
      console.error('Failed to delete all history:', err);
      setError('Failed to delete reading history');
    } finally {
      setDeletingAll(false);
    }
  };

  const { data: comics, isLoading: comicsLoading } = useQuery({
    queryKey: ['comics'],
    queryFn: () => fetchComics(),
    staleTime: 5 * 60 * 1000,
  });

  useEffect(() => {
    const loadHistory = async () => {
      try {
        setError(null);
        
        const allHistory = rawHistoryRef.current ?? (await getReadingHistory());
        rawHistoryRef.current = allHistory;

                const comicIndex = new Map<string, any>();
                for (const c of comics ?? []) {
                  const extId = String(c.extension_id ?? '').toLowerCase();
                  for (const v of [c.ext_id, c.slug, c.id != null ? String(c.id) : undefined]) {
                    if (v != null) comicIndex.set(`${extId}::${String(v).toLowerCase()}`, c);
                  }
                }

                const formattedHistory: HistoryItem[] = allHistory.map((item: any) => {
                  const comic = comicIndex.get(
                    `${String(item.extension_id ?? '').toLowerCase()}::${String(item.ext_id ?? '').toLowerCase()}`,
                  );
          
          let lastRead = null;
          if (item.last_read) {
            lastRead = item.last_read;
          } else if (item.history) {
            const entries = Object.values(item.history);
            if (entries.length > 0) {
              lastRead = entries[0];
            }
          }
          
          if (!lastRead) return null;
          
          return {
            extension_id: item.extension_id,
            id: item.ext_id,
            chapter_number: lastRead.chapter_number,
            chapter_slug: lastRead.chapter_slug,
            title: lastRead.title || `Chapter ${lastRead.chapter_number}`,
            page_number: lastRead.page_number || 1,
            read_at: lastRead.read_at || item.updated_at || new Date().toISOString(),
            comic_title: comic?.title || 'Unknown Comic',
            // Library comic cover first, then the cover stored in the
            // reading history itself (works read straight from an
            // extension may never have been added to the library).
            cover: comic?.cover || comic?.cover_url || item.cover || lastRead.cover || '',
          };
        }).filter(Boolean) as HistoryItem[];

        formattedHistory.sort((a, b) => 
          new Date(b.read_at).getTime() - new Date(a.read_at).getTime()
        );

        setHistoryItems(formattedHistory);
      } catch (err) {
        console.error('Failed to load history:', err);
        setError('Failed to load reading history');
      } finally {
        setIsLoading(false);
      }
    };

    void loadHistory();
  }, [comics]);

  const handleContinueReading = (item: HistoryItem) => {
    navigate(`/chapter/${encodeURIComponent(item.extension_id)}/${encodeURIComponent(item.id)}/${encodeURIComponent(String(item.chapter_number))}`);
  };

  const handleDeleteHistory = async (item: HistoryItem) => {
    if (!confirm(`Remove "${item.comic_title}" from reading history?`)) return;
    try {
      await deleteReadingHistory(item.extension_id, item.id);
      setHistoryItems(prev => prev.filter(h => !(h.extension_id === item.extension_id && h.id === item.id)));
    } catch (err) {
      console.error('Failed to delete history:', err);
      setError('Failed to delete history');
    }
  };

  const formatDate = (dateString: string) => {
    try {
      const date = new Date(dateString);
      if (isNaN(date.getTime())) return 'Recently';
      
      const now = new Date();
      const diffMs = now.getTime() - date.getTime();
      const diffMin = Math.floor(diffMs / 60000);
      const diffHour = Math.floor(diffMin / 60);
      const diffDay = Math.floor(diffHour / 24);
      const diffWeek = Math.floor(diffDay / 7);
      const diffMonth = Math.floor(diffDay / 30);
      const diffYear = Math.floor(diffDay / 365);

      if (diffMin < 1) return 'Just now';
      if (diffMin < 60) return `${diffMin}m ago`;
      if (diffHour < 24) return `${diffHour}h ago`;
      if (diffDay < 7) return `${diffDay}d ago`;
      if (diffWeek < 4) return `${diffWeek}w ago`;
      if (diffMonth < 12) return `${diffMonth}mo ago`;
      return `${diffYear}y ago`;
    } catch {
      return 'Recently';
    }
  };

  const isLoadingState = isLoading || comicsLoading;

  if (isLoadingState) {
    return (
      <Box sx={{ display: 'flex', height: '100vh', justifyContent: 'center', alignItems: 'center' }}>
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    );
  }

  if (error) {
    return (
      <Box sx={{ p: 3 }}>
        <Alert severity="error" sx={{ mb: 2 }}>
          {error}
        </Alert>
        <Button variant="contained" onClick={() => window.location.reload()}>
          Retry
        </Button>
      </Box>
    );
  }

  return (
    <Box sx={{ minHeight: '100vh' }}>
      <CssBaseline />
      <Container maxWidth="md" sx={{ py: 4 }}>

        <Box
          sx={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 2,
            flexWrap: 'wrap',
            mb: 3,
          }}
        >
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
            <HistoryIcon sx={{ color: theme.palette.text.primary }} />
            <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
              History
            </Typography>
          </Box>
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
            <TextField
              size="small"
              placeholder="Search history..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              sx={{ width: 240 }}
              InputProps={{
                startAdornment: (
                  <InputAdornment position="start">
                    <SearchIcon fontSize="small" />
                  </InputAdornment>
                ),
              }}
            />
            <Tooltip title="Delete all history">
              <span>
                <IconButton
                  color="error"
                  aria-label="Delete all history"
                  disabled={historyItems.length === 0 || deletingAll}
                  onClick={handleDeleteAllHistory}
                  sx={{
                    border: `1px solid ${theme.palette.divider}`,
                    bgcolor: theme.palette.action.hover,
                  }}
                >
                  <DeleteSweepIcon fontSize="small" />
                </IconButton>
              </span>
            </Tooltip>
          </Box>
        </Box>

        {historyItems.length === 0 ? (
          <Paper
            elevation={0}
            sx={{
              p: 6,
              textAlign: 'center',
              bgcolor: theme.palette.background.paper,
              borderRadius: 2,
              border: `1px dashed ${theme.palette.divider}`,
            }}
          >
            <HistoryIcon sx={{ fontSize: 64, color: theme.palette.text.disabled, mb: 2 }} />
            <Typography variant="h6" sx={{ color: theme.palette.text.secondary, mb: 1 }}>
              No reading history yet
            </Typography>
            <Typography variant="body2" sx={{ color: theme.palette.text.disabled }}>
              Start reading a comic to track your progress here
            </Typography>
            <Button
              variant="contained"
              onClick={() => navigate('/browse')}
              sx={{ mt: 2 }}
            >
              Browse Comics
            </Button>
          </Paper>
        ) : (
          <Paper
            elevation={0}
            sx={{
              bgcolor: 'transparent',
              borderRadius: 2,
              overflow: 'hidden',
            }}
          >
            {filteredItems.length === 0 && (
              <Typography variant="body2" sx={{ color: theme.palette.text.disabled, textAlign: 'center', py: 4 }}>
                No history matches "{searchQuery}"
              </Typography>
            )}
            <List disablePadding>
              {filteredItems.map((item, index) => (
                <Box key={`${item.extension_id}-${item.id}-${item.chapter_number}-${index}`}>
                  <Paper
                    elevation={0}
                    sx={{
                      bgcolor: theme.palette.background.paper,
                      borderRadius: 2,
                      border: `1px solid ${theme.palette.divider}`,
                      mb: 1,
                      transition: 'all 0.2s ease',
                      '&:hover': {
                        borderColor: theme.palette.primary.main,
                        boxShadow: theme.customShadows?.sm || '0 2px 8px rgba(0,0,0,0.08)',
                      },
                    }}
                  >
                    <ListItem
                      disablePadding
                      secondaryAction={
                        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mr: 1 }}>
                          <IconButton
                            size="small"
                            color="error"
                            aria-label="Delete history"
                            onClick={(e) => {
                              e.stopPropagation();
                              handleDeleteHistory(item);
                            }}
                          >
                            <DeleteIcon fontSize="small" />
                          </IconButton>
                          <Button
                            size="small"
                            variant="contained"
                            endIcon={<ArrowForwardIcon />}
                            onClick={(e) => {
                              e.stopPropagation();
                              handleContinueReading(item);
                            }}
                            sx={{
                              textTransform: 'none',
                              fontSize: '0.7rem',
                              py: 0.5,
                              px: 1.5,
                            }}
                          >
                            Continue
                          </Button>
                        </Box>
                      }
                    >
                      <ListItemButton
                        onClick={() => handleContinueReading(item)}
                        sx={{
                          py: 1.5,
                          px: 2,
                          borderRadius: 2,
                          '&:hover': {
                            bgcolor: theme.palette.action.hover,
                            borderRadius: 2,
                          },
                        }}
                      >
                        <ListItemAvatar>
                          <Box sx={{ position: 'relative', width: 56, height: 56, borderRadius: 1, mr: 2, overflow: 'hidden', flexShrink: 0, bgcolor: `${theme.palette.primary.main}1a` }}>
                            <Avatar
                              variant="rounded"
                              sx={{
                                position: 'absolute',
                                inset: 0,
                                width: '100%',
                                height: '100%',
                                bgcolor: 'transparent',
                                color: theme.palette.primary.main,
                              }}
                            >
                              {item.comic_title.charAt(0)}
                            </Avatar>
                            {item.cover && (
                              <Box
                                component="img"
                                src={item.cover}
                                alt={item.comic_title}
                                referrerPolicy="no-referrer"
                                onError={(e: any) => { e.currentTarget.style.display = 'none'; }}
                                sx={{ position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
                              />
                            )}
                          </Box>
                        </ListItemAvatar>
                        <ListItemText
                          primary={
                            <Typography
                              variant="body1"
                              sx={{
                                color: theme.palette.text.primary,
                                fontWeight: 500,
                              }}
                            >
                              {item.comic_title !== 'Unknown Comic' ? item.comic_title : (item.title || 'Unknown Comic')}
                            </Typography>
                          }
                          secondary={
                            <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mt: 0.5 }}>
                              {`Read Chapter ${item.chapter_number} in ${formatDate(item.read_at)}`}
                            </Typography>
                          }
                        />
                      </ListItemButton>
                    </ListItem>
                  </Paper>
                </Box>
              ))}
            </List>
          </Paper>
        )}
      </Container>
    </Box>
  );
}