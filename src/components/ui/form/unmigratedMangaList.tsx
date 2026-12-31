import { useState, useEffect } from 'react';
import {
  Box,
  Paper,
  Typography,
  List,
  ListItem,
  ListItemButton,
  ListItemText,
  Chip,
  CircularProgress,
  useTheme,
  Snackbar,
  Alert,
  IconButton,
  Button,
} from '@mui/material';
import DeleteIcon from '@mui/icons-material/Delete';
import { fetchUnassignedComics, deleteUnmigratedComic } from '~/components';

const cleanDescription = (text: string | null | undefined): string => {
  if (!text) return '';
  let cleaned = text
    .replace(/\\[.*?\\]/g, '')
    .replace(/\[.*?\]/g, '')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\*.*?\*/g, '')
    .replace(/\(Source:.*\)/gi, '')
    .replace(/\(Source.*\)/gi, '')
    .trim();
  cleaned = cleaned.replace(/\s+/g, ' ');
  if (cleaned.length > 80) {
    cleaned = cleaned.slice(0, 80) + '...';
  }
  return cleaned;
};

const truncateTitle = (title: string | null | undefined, maxLen = 48): string => {
  if (!title) return 'Untitled';
  return title.length > maxLen ? title.slice(0, maxLen).trimEnd() + '…' : title;
};

export function UnmigratedComics() {
  const theme = useTheme();
  const [comics, setComics] = useState<any[]>([]);
  const [loading, setLoading] = useState(true);
  const [visibleCount, setVisibleCount] = useState(40);
  const [snackbar, setSnackbar] = useState<{
    open: boolean;
    message: string;
    severity: 'success' | 'error';
  }>({ open: false, message: '', severity: 'success' });

  const closeSnackbar = () => setSnackbar((prev) => ({ ...prev, open: false }));

  const notify = (message: string, severity: 'success' | 'error' = 'success') => {
    setSnackbar({ open: true, message, severity });
  };

  // Fetch the unmigrated list exactly once when the settings page mounts.
  // There is deliberately no refresh button and no `library.updated` watcher:
  // repeated reloads here churn the connection pool (the "too many concurrent
  // connections" error) while this panel is open.
  useEffect(() => {
    let active = true;
    fetchUnassignedComics()
      .then((data) => {
        if (active) setComics(data ?? []);
      })
      .catch((error) => {
        if (active) notify((error as Error).message || 'Failed to load unmigrated comics', 'error');
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, []);

  const handleDelete = async (comicId: number, e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await deleteUnmigratedComic(comicId);
      setComics((prev) => prev.filter((c) => c.id !== comicId));
      notify('Unmigrated comic deleted');
    } catch (error) {
      notify((error as Error).message || 'Failed to delete comic', 'error');
    }
  };

  return (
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
      <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: { xs: 1.5, sm: 2 }, flexWrap: 'wrap', gap: 1 }}>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
            Unmigrated Data
          </Typography>
          <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
            {comics.length} comic(s) without an assigned source
          </Typography>
        </Box>
      </Box>

      {loading ? (
        <Box sx={{ display: 'flex', justifyContent: 'center', py: 4 }}>
          <CircularProgress />
        </Box>
      ) : comics.length === 0 ? (
        <Box sx={{ textAlign: 'center', py: 4 }}>
          <Typography variant="body1" sx={{ color: theme.palette.text.secondary }}>
            No unmigrated comics
          </Typography>
          <Typography variant="body2" sx={{ color: theme.palette.text.disabled }}>
            Import bookmarks or a backup JSON to add unmigrated comics.
          </Typography>
        </Box>
      ) : (
        <>
        <List disablePadding>
          {comics.slice(0, visibleCount).map((comic) => (
            <ListItem
              key={comic.id}
              sx={{
                borderBottom: `1px solid ${theme.palette.divider}`,
                px: { xs: 1, sm: 0 },
                mb: 1,
                borderRadius: 1,
                '&:hover': { bgcolor: theme.palette.action.hover },
                minHeight: { xs: 72, sm: 80 },
              }}
            >
              <ListItemButton sx={{ px: 1, py: { xs: 0.5, sm: 0.5 }, width: '100%', display: 'flex', alignItems: 'center' }}>
                <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, width: '100%' }}>
                  {comic.cover ? (
                    <Box
                      sx={{
                        width: { xs: 40, sm: 56 },
                        height: { xs: 56, sm: 80 },
                        borderRadius: 1,
                        overflow: 'hidden',
                        flexShrink: 0,
                        bgcolor: 'rgba(255,255,255,0.03)',
                      }}
                    >
                      <img
                        src={comic.cover}
                        alt={comic.title || 'Untitled'}
                        referrerPolicy="no-referrer"
                        loading="lazy"
                        style={{
                          width: '100%',
                          height: '100%',
                          objectFit: 'cover',
                          display: 'block',
                        }}
                        onError={(e) => {
                          (e.target as HTMLImageElement).style.display = 'none';
                        }}
                      />
                    </Box>
                  ) : (
                    <Box
                      sx={{
                        width: { xs: 40, sm: 56 },
                        height: { xs: 56, sm: 80 },
                        borderRadius: 1,
                        flexShrink: 0,
                        bgcolor: 'rgba(255,255,255,0.03)',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                      }}
                    >
                      <Typography variant="caption" sx={{ color: theme.palette.text.disabled }}>
                        No Cover
                      </Typography>
                    </Box>
                  )}
                  <Box sx={{ flex: 1, minWidth: 0 }}>
                    <ListItemText
                      primary={truncateTitle(comic.title)}
                      primaryTypographyProps={{
                        sx: {
                          fontWeight: 600,
                          whiteSpace: 'nowrap',
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          maxWidth: '100%',
                          fontSize: { xs: '0.95rem', sm: '1rem' },
                        },
                      }}
                      secondary={
                        <Typography
                          variant="body2"
                          sx={{
                            color: theme.palette.text.secondary,
                            whiteSpace: 'pre-wrap',
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            display: '-webkit-box',
                            WebkitLineClamp: 2,
                            WebkitBoxOrient: 'vertical',
                            fontSize: { xs: '0.8rem', sm: '0.85rem' },
                            mt: 0.25,
                            lineHeight: 1.3,
                          }}
                        >
                          {cleanDescription(comic.description)}
                        </Typography>
                      }
                    />
                    <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, mt: { xs: 0.5, sm: 0.5 }, flexWrap: 'wrap' }}>
                      {comic.status && (
                        <Chip
                          label={comic.status}
                          size="small"
                          sx={{ fontSize: '0.65rem', height: 16 }}
                          color="secondary"
                        />
                      )}
                      <Chip
                        label="Unmigrated"
                        size="small"
                        sx={{ bgcolor: `${theme.palette.warning.main}33`, color: theme.palette.warning.main, fontSize: '0.65rem', height: 20 }}
                        color="warning"
                      />
                      <IconButton
                        size="small"
                        onClick={(e) => handleDelete(comic.id, e)}
                        sx={{ p: 0 }}
                        title="Delete"
                      >
                        <DeleteIcon fontSize="small" />
                      </IconButton>
                    </Box>
                  </Box>
                </Box>
              </ListItemButton>
            </ListItem>
          ))}
        </List>
        {visibleCount < comics.length && (
          <Box sx={{ display: 'flex', justifyContent: 'center', pt: 1.5 }}>
            <Button size="small" onClick={() => setVisibleCount((count) => count + 60)}>
              Show {Math.min(60, comics.length - visibleCount)} more of {comics.length}
            </Button>
          </Box>
        )}
        </>
      )}

      <Snackbar
        open={snackbar.open}
        autoHideDuration={5000}
        onClose={closeSnackbar}
        anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }}
      >
        <Alert
          onClose={closeSnackbar}
          severity={snackbar.severity}
          sx={{
            bgcolor: theme.palette.glass.main,
            backdropFilter: 'blur(18px) saturate(140%)',
            color: theme.palette.text.primary,
            borderRadius: 2,
          }}
        >
          {snackbar.message}
        </Alert>
      </Snackbar>
    </Paper>
  );
}
