import {
  Box,
  Paper,
  Typography,
  LinearProgress,
  Chip,
  Button,
  List,
  ListItem,
  ListItemText,
  useTheme,
} from '@mui/material';
import DownloadIcon from '@mui/icons-material/Download';
import { useDownloadQueue } from '~/components';

export function DownloadQueueForm() {
  const theme = useTheme();
  const { items, clearFinished } = useDownloadQueue();

  const statusColor = (status: string) =>
    status === 'done' ? 'success' : status === 'error' ? 'error' : 'primary';

  return (
    <Paper
      elevation={0}
      sx={{
        p: 3,
        bgcolor: theme.palette.glass.main,
        backdropFilter: 'blur(18px) saturate(140%)',
        borderRadius: 2,
        border: `1px solid ${theme.palette.divider}`,
      }}
    >
      <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 2 }}>
        <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
          Download Queue
        </Typography>
        <Button
          size="small"
          variant="outlined"
          onClick={clearFinished}
          disabled={!items.some((i) => i.status !== 'downloading')}
        >
          Clear Finished
        </Button>
      </Box>

      {items.length === 0 ? (
        <Box sx={{ textAlign: 'center', py: 4 }}>
          <DownloadIcon sx={{ fontSize: 48, color: theme.palette.text.disabled, mb: 1 }} />
          <Typography variant="body1" sx={{ color: theme.palette.text.secondary }}>
            No downloads yet
          </Typography>
          <Typography variant="body2" sx={{ color: theme.palette.text.disabled }}>
            Chapters you download from a title page will appear here.
          </Typography>
        </Box>
      ) : (
        <List disablePadding>
          {items.map((item) => (
            <ListItem
              key={item.key}
              sx={{
                borderBottom: `1px solid ${theme.palette.divider}`,
                px: 0,
                flexDirection: 'column',
                alignItems: 'stretch',
              }}
            >
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, width: '100%' }}>
                <ListItemText
                  primary={item.chapterTitle}
                  secondary={`${item.title} · ${item.extensionId}${item.mediaType ? ` · .${item.mediaType}` : ''}`}
                  primaryTypographyProps={{ sx: { color: theme.palette.text.primary, fontWeight: 600 } }}
                  secondaryTypographyProps={{ sx: { color: theme.palette.text.secondary } }}
                />
                <Chip
                  label={
                    item.status === 'downloading'
                      ? `Downloading ${Math.round(item.progress)}%`
                      : item.status
                  }
                  size="small"
                  color={statusColor(item.status) as any}
                  variant={item.status === 'downloading' ? 'outlined' : 'filled'}
                />
              </Box>
              {item.status === 'downloading' && (
                <LinearProgress
                  variant="determinate"
                  value={item.progress}
                  sx={{ width: '100%', mt: 1, borderRadius: 1 }}
                />
              )}
              {item.status === 'error' && item.error && (
                <Typography variant="caption" color="error" sx={{ mt: 0.5 }}>
                  {item.error}
                </Typography>
              )}
            </ListItem>
          ))}
        </List>
      )}
    </Paper>
  );
}
