import { useState, useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useQueryClient } from '@tanstack/react-query';
import { fetchTags, saveTag, deleteTag, reorderTags } from '~/components';
import { clearCachedComics } from '~/components/service/cache/idb';
import {
  Box,
  Paper,
  Typography,
  TextField,
  Alert,
  CircularProgress,
  List,
  ListItem,
  IconButton,
  Tooltip,
  Snackbar,
  useTheme,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import DeleteIcon from '@mui/icons-material/Delete';
import EditIcon from '@mui/icons-material/Edit';
import DragIndicatorIcon from '@mui/icons-material/DragIndicator';

interface Tag {
  id: number;
  name: string;
  color: string | null;
  sort_order: number;
  created_at: string;
}

interface SnackbarState {
  open: boolean;
  message: string;
  severity: 'success' | 'error';
}

export function TagsTab() {
  const { t } = useTranslation();
  const theme = useTheme();
  const queryClient = useQueryClient();
  const [tags, setTags] = useState<Tag[]>([]);
  const [newTagName, setNewTagName] = useState('');
  const [settingsLoading, setSettingsLoading] = useState(true);
  const [snackbar, setSnackbar] = useState<SnackbarState>({
    open: false,
    message: '',
    severity: 'success',
  });
  const [editingTagId, setEditingTagId] = useState<number | null>(null);
  const [editTagName, setEditTagName] = useState('');
  const tagsRef = useRef<Tag[]>([]);
  const dragRef = useRef<number | null>(null);
  const [draggingId, setDraggingId] = useState<number | null>(null);

  useEffect(() => {
    tagsRef.current = tags;
  }, [tags]);

  const loadSettings = async () => {
    try {
      setSettingsLoading(true);
      const created = await fetchTags();
      setTags(created || []);
    } catch (error) {
      console.error('Failed to load tags:', error);
    } finally {
      setSettingsLoading(false);
    }
  };

  const handleAddTag = async () => {
    if (!newTagName.trim()) return;

    try {
      const tag = await saveTag({
        name: newTagName.trim(),
      });
      setTags(prev => [...prev, tag]);
      setNewTagName('');
      void clearCachedComics();
      void queryClient.invalidateQueries({ queryKey: ['libraryComics'] });
      void queryClient.invalidateQueries({ queryKey: ['comicsWithTags'] });
      setSnackbar({
        open: true,
        message: t('tags.created', { name: tag.name }),
        severity: 'success',
      });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || t('tags.create_failed'),
        severity: 'error',
      });
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      handleAddTag();
    }
  };

  const handleDeleteTag = async (tagId: number, tagName: string) => {
    if (!confirm(t('tags.delete_confirm', { name: tagName }))) return;

    try {
      await deleteTag(tagId);
      setTags(prev => prev.filter(t => t.id !== tagId));
      void clearCachedComics();
      void queryClient.invalidateQueries({ queryKey: ['libraryComics'] });
      void queryClient.invalidateQueries({ queryKey: ['comicsWithTags'] });
      setSnackbar({
        open: true,
        message: t('tags.deleted', { name: tagName }),
        severity: 'success',
      });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || t('tags.delete_failed'),
        severity: 'error',
      });
    }
  };

  const handleEditTag = async (tagId: number, newName: string) => {
    if (!newName.trim()) return;

    try {
      const updatedTag = await saveTag({
        id: tagId,
        name: newName.trim(),
      });
      setTags(prev => prev.map(t => t.id === tagId ? { ...t, name: updatedTag.name } : t));
      setEditingTagId(null);
      setEditTagName('');
      void clearCachedComics();
      void queryClient.invalidateQueries({ queryKey: ['libraryComics'] });
      void queryClient.invalidateQueries({ queryKey: ['comicsWithTags'] });
      setSnackbar({
        open: true,
        message: t('tags.renamed', { name: updatedTag.name }),
        severity: 'success',
      });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || t('tags.rename_failed'),
        severity: 'error',
      });
    }
  };

  const startEditTag = (tag: Tag) => {
    setEditingTagId(tag.id);
    setEditTagName(tag.name);
  };

  const cancelEditTag = () => {
    setEditingTagId(null);
    setEditTagName('');
  };

  const getSortedTags = (source: Tag[] = tags) =>
    source.slice().sort((a, b) => (a.sort_order || 0) - (b.sort_order || 0));

  const handleDragMove = (event: PointerEvent) => {
    const draggedId = dragRef.current;
    if (draggedId === null) return;

    const rows = Array.from(document.querySelectorAll<HTMLElement>('[data-tag-row]'));
    if (rows.length === 0) return;

    let targetIndex = rows.length - 1;
    for (let i = 0; i < rows.length; i++) {
      const rect = rows[i].getBoundingClientRect();
      if (event.clientY < rect.top + rect.height / 2) {
        targetIndex = i;
        break;
      }
    }

    const ordered = getSortedTags(tagsRef.current);
    const currentIndex = ordered.findIndex((t) => t.id === draggedId);
    if (currentIndex === -1 || currentIndex === targetIndex) return;

    const [moved] = ordered.splice(currentIndex, 1);
    ordered.splice(targetIndex, 0, moved);
    setTags(ordered.map((t, idx) => ({ ...t, sort_order: idx })));
  };

  const handleDragEnd = () => {
    window.removeEventListener('pointermove', handleDragMove);
    window.removeEventListener('pointerup', handleDragEnd);
    window.removeEventListener('pointercancel', handleDragEnd);

    const draggedId = dragRef.current;
    dragRef.current = null;
    setDraggingId(null);
    if (draggedId === null) return;

    const ordered = getSortedTags(tagsRef.current);
    reorderTags({ tag_ids: ordered.map((t) => t.id) })
      .then(() => {
        void clearCachedComics();
        void queryClient.invalidateQueries({ queryKey: ['libraryComics'] });
        void queryClient.invalidateQueries({ queryKey: ['comicsWithTags'] });
        setSnackbar({
          open: true,
          message: t('tags.order_saved'),
          severity: 'success',
        });
      })
      .catch((error) => {
        console.error('Failed to reorder tags:', error);
        setSnackbar({
          open: true,
          message: t('tags.order_failed'),
          severity: 'error',
        });
        loadSettings();
      });
  };

  const startDrag = (event: React.PointerEvent, tagId: number) => {
    event.preventDefault();
    dragRef.current = tagId;
    setDraggingId(tagId);
    window.addEventListener('pointermove', handleDragMove);
    window.addEventListener('pointerup', handleDragEnd);
    window.addEventListener('pointercancel', handleDragEnd);
  };

  const closeSnackbar = () => {
    setSnackbar({ ...snackbar, open: false });
  };

  useEffect(() => {
    loadSettings();
  }, []);

  if (settingsLoading) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', py: 4 }}>
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    );
  }

  return (
    <>
      <Paper 
        elevation={0}
        sx={{ 
          p: 3,
          bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
        }}
      >
        <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mb: 3 }}>
          <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
            {t('tags.title')}
          </Typography>
          <Typography variant="body2" sx={{ color: theme.palette.text.secondary, display: { xs: 'none', sm: 'block' } }}>
            {t('tags.description')}
          </Typography>
        </Box>

        <Box sx={{ display: 'flex', gap: 2, mb: 3, flexWrap: 'wrap', alignItems: 'flex-end' }}>
          <TextField
            fullWidth
            variant="outlined"
            label={t('tags.tag_name')}
            value={newTagName}
            onChange={(e) => setNewTagName(e.target.value)}
            onKeyDown={handleKeyDown}
            sx={{ minWidth: 200, flex: 1 }}
            placeholder={t('tags.tag_name_placeholder')}
          />
        </Box>

        {tags.length === 0 ? (
          <Box sx={{ textAlign: 'center', py: 4 }}>
            <Typography variant="body2" sx={{ color: theme.palette.text.disabled }}>
              {t('tags.no_tags')}
            </Typography>
          </Box>
        ) : (
          <List disablePadding>
            {getSortedTags().map((tag) => {
              const isDragging = draggingId === tag.id;

              return (
                <ListItem
                  key={tag.id}
                  data-tag-row
                  sx={{
                    borderBottom: `1px solid ${theme.palette.divider}`,
                    py: 1,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    opacity: isDragging ? 0.55 : 1,
                    bgcolor: isDragging ? theme.palette.action.selected : 'transparent',
                    transition: 'opacity 0.15s ease, background-color 0.15s ease',
                    userSelect: 'none',
                  }}
                >
                  <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flex: 1, minWidth: 0 }}>
                    <Tooltip title={t('tags.drag_to_reorder')} enterTouchDelay={0}>
                      <IconButton
                        size="small"
                        onPointerDown={(e) => startDrag(e, tag.id)}
                        sx={{
                          touchAction: 'none',
                          cursor: 'grab',
                          color: theme.palette.text.secondary,
                          '&:active': { cursor: 'grabbing' },
                        }}
                        aria-label={`Reorder ${tag.name}`}
                      >
                        <DragIndicatorIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                    {editingTagId === tag.id ? (
                      <TextField
                        value={editTagName}
                        onChange={(e) => setEditTagName(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            handleEditTag(tag.id, editTagName);
                          } else if (e.key === 'Escape') {
                            cancelEditTag();
                          }
                        }}
                        autoFocus
                        size="small"
                        sx={{ minWidth: 200 }}
                      />
                    ) : (
                      <Typography variant="body1" sx={{ color: theme.palette.text.primary }}>
                        {tag.name}
                      </Typography>
                    )}
                  </Box>
                  <Box className="action-buttons" sx={{ display: 'flex', gap: 0.5 }}>
                    {editingTagId === tag.id ? (
                      <>
                        <IconButton
                          size="small"
                          onClick={() => handleEditTag(tag.id, editTagName)}
                          color="primary"
                          aria-label="Save"
                        >
                          <AddIcon fontSize="small" />
                        </IconButton>
                        <IconButton
                          size="small"
                          onClick={cancelEditTag}
                          color="inherit"
                          aria-label="Cancel"
                        >
                          <DeleteIcon fontSize="small" />
                        </IconButton>
                      </>
                    ) : (
                      <>
                        <Tooltip title={t('tags.edit')}>
                          <IconButton
                            size="small"
                            onClick={() => startEditTag(tag)}
                            color="inherit"
                            aria-label="Edit tag"
                          >
                            <EditIcon fontSize="small" style={{ color: 'white' }} />
                          </IconButton>
                        </Tooltip>
                        <Tooltip title={t('tags.delete')}>
                          <IconButton
                            size="small"
                            onClick={() => handleDeleteTag(tag.id, tag.name)}
                            color="error"
                            aria-label="Delete tag"
                          >
                            <DeleteIcon fontSize="small" style={{ color: 'white' }} />
                          </IconButton>
                        </Tooltip>
                      </>
                    )}
                  </Box>
                </ListItem>
              )})}
          </List>
        )}
      </Paper>

      <Snackbar
        open={snackbar.open}
        autoHideDuration={6000}
        onClose={closeSnackbar}
        anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }}
      >
        <Alert
          onClose={closeSnackbar}
          severity={snackbar.severity}
          sx={{ 
            bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)', 
            color: theme.palette.text.primary,
            borderRadius: 2,
            '& .MuiAlert-icon': { color: snackbar.severity === 'success' ? theme.palette.success.main : theme.palette.error.main },
          }}
        >
          {snackbar.message}
        </Alert>
      </Snackbar>
    </>
  );
}