import { useState, useEffect, useRef } from 'react';
import {
  Box,
  Paper,
  Typography,
  Button,
  Checkbox,
  List,
  ListItem,
  ListItemButton,
  ListItemText,
  Tabs,
  Tab,
  CircularProgress,
  Snackbar,
  Alert,
  useTheme,
} from '@mui/material';
import {
  CloudDownload,
  Restore,
  FileUpload,
  AutoFixHigh,
} from '@mui/icons-material';
import {
  PyrenzDropzone,
} from '~/components/theme';
import { open } from '@tauri-apps/plugin-dialog';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { isTauriRuntime } from '~/api/runtime';
import {
  fetchBackupData,
  restoreBackup,
  importBackupManga,
  autoMigrate,
  importBookmarks,
} from '~/components';

const CATEGORIES: { key: string; label: string }[] = [
  { key: 'sources', label: 'Sources' },
  { key: 'trackers', label: 'Trackers' },
  { key: 'comics', label: 'Library (comics/novels/anime)' },
  { key: 'tags', label: 'Tags' },
  { key: 'tracked', label: 'Tracked series' },
  { key: 'reading_history', label: 'Reading history' },
  { key: 'settings', label: 'App settings' },
];

export function BackupRestoreForm() {
  const theme = useTheme();
  const [selected, setSelected] = useState<Record<string, boolean>>({ sources: false, trackers: false, comics: false, tags: false, tracked: false, reading_history: false, settings: false });
  const [backupLoading, setBackupLoading] = useState(false);
  const [migrateLoading, setMigrateLoading] = useState(false);
  const [restoreDragOver, setRestoreDragOver] = useState(false);
  const [importDragOver, setImportDragOver] = useState(false);
  const [snackbar, setSnackbar] = useState<{
    open: boolean;
    message: string;
    severity: 'success' | 'error';
  }>({ open: false, message: '', severity: 'success' });
  const [activeTab, setActiveTab] = useState<'backup' | 'restore' | 'import' | 'migrate'>('backup');
  const [migrateTab, setMigrateTab] = useState<'comic' | 'novel' | 'anime'>('comic');
  const [bookmarkDragOver, setBookmarkDragOver] = useState(false);
  const [importingBookmarks, setImportingBookmarks] = useState(false);
  const jsonInputRef = useRef<HTMLInputElement | null>(null);
  const htmlInputRef = useRef<HTMLInputElement | null>(null);
  const browserPickRef = useRef<((file: File | null) => void) | null>(null);

  const toggleCategory = (key: string) => {
    setSelected((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const closeSnackbar = () => setSnackbar((prev) => ({ ...prev, open: false }));

  const notify = (message: string, severity: 'success' | 'error' = 'success') => {
    setSnackbar({ open: true, message, severity });
  };

  const handleFileRead = (file: File): Promise<string> =>
    new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result as string);
      reader.onerror = () => reject(reader.error);
      reader.readAsText(file);
    });

  const pickJsonFile = async (): Promise<File | null> => {
    if (!isTauriRuntime()) {
      return await new Promise<File | null>((resolve) => {
        browserPickRef.current = resolve;
        jsonInputRef.current?.click();
      });
    }
    try {
      const picked = await open({
        multiple: false,
        filters: [{ name: 'JSON', extensions: ['json'] }],
      });
      if (!picked || Array.isArray(picked)) return null;
      const text = await invoke<string>('read_text_file', { path: picked });
      const name = picked.split(/[\\/]/).pop() || 'backup.json';
      return new File([text], name, { type: 'application/json' });
    } catch (error) {
      notify((error as Error).message || 'Failed to open file', 'error');
      return null;
    }
  };

  const pickHtmlFile = async (): Promise<File | null> => {
    if (!isTauriRuntime()) {
      return await new Promise<File | null>((resolve) => {
        browserPickRef.current = resolve;
        htmlInputRef.current?.click();
      });
    }
    try {
      const picked = await open({
        multiple: false,
        filters: [{ name: 'HTML', extensions: ['html'] }],
      });
      if (!picked || Array.isArray(picked)) return null;
      const text = await invoke<string>('read_text_file', { path: picked });
      const name = picked.split(/[\\/]/).pop() || 'bookmarks.html';
      return new File([text], name, { type: 'text/html' });
    } catch (error) {
      notify((error as Error).message || 'Failed to open file', 'error');
      return null;
    }
  };

  const handleBackup = async () => {
    setBackupLoading(true);
    try {
      const selectedKeys = CATEGORIES.filter((c) => selected[c.key] === true).map((c) => c.key);
      const include = selectedKeys.length > 0 ? selectedKeys : undefined;
      const data = await fetchBackupData({ include });
      const filename = `wzread-backup-${new Date().toISOString().slice(0, 10)}.json`;
      const json = JSON.stringify(data, null, 2);
      try {
        const saved = await invoke<string>('save_text_to_downloads', { filename, text: json });
        notify(`Backup saved to ${saved}`);
      } catch {
        const blob = new Blob([json], { type: 'application/json' });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = filename;
        document.body.appendChild(a);
        a.click();
        document.body.removeChild(a);
        URL.revokeObjectURL(url);
        notify('Backup downloaded');
      }
    } catch (error) {
      notify((error as Error).message || 'Failed to create backup', 'error');
    } finally {
      setBackupLoading(false);
    }
  };

  const handleRestore = async (file: File) => {
    try {
      const text = await handleFileRead(file);
      const data = JSON.parse(text);
      await restoreBackup(data);
      notify('Backup restored successfully');
    } catch (error) {
      notify((error as Error).message || 'Failed to restore backup', 'error');
    }
  };

  const handleImportManga = async (file: File) => {
    try {
      const text = await handleFileRead(file);
      const data = JSON.parse(text);
      const result = await importBackupManga(data);
      notify(
        `Imported ${result.created.length} comic(s) as unmigrated. Use Auto-migrate to assign sources.`,
      );
    } catch (error) {
      notify((error as Error).message || 'Failed to import manga', 'error');
    }
  };

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (disposed) return;
        if (event.payload.type !== 'drop') return;
        const path = event.payload.paths?.[0];
        if (!path) return;
        const handler = activeTab === 'import' ? handleImportManga : handleRestore;
        void invoke<string>('read_text_file', { path })
          .then((text) => {
            const name = path.split(/[\\/]/).pop() || 'backup.json';
            void handler(new File([text], name, { type: 'application/json' }));
          })
          .catch((error) => notify((error as Error).message || 'Failed to read dropped file', 'error'));
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      if (unlisten) unlisten();
    };
  }, [activeTab]);

  const handleAutoMigrate = async () => {
    setMigrateLoading(true);
    try {
      const result = await autoMigrate();
      const autoAssigned = result?.auto_assigned ?? 0;
      const needsChoice = result?.needs_choice ?? 0;
      const total = result?.total ?? 0;
      const migrated = result?.migrated ?? [];

      const notMigrated = migrated.filter((m: any) => m.migrated === false);
      const noMatchCount = notMigrated.filter((m: any) => !m.needs_choice).length;

      let message = `Auto-migrated ${autoAssigned} of ${total} comic(s).`;
      if (noMatchCount > 0) {
        message += ` ${noMatchCount} comic(s) have no matching extension. Please check if you have the extension installed.`;
      }
      if (needsChoice > 0) {
        message += ` ${needsChoice} comic(s) have duplicate titles across extensions and need manual assignment.`;
      }

      notify(message);
    } catch (error) {
      notify((error as Error).message || 'Auto-migrate failed', 'error');
    } finally {
      setMigrateLoading(false);
    }
  };

  const handleImportBookmarks = async (file: File) => {
    if (importingBookmarks) return;
    setImportingBookmarks(true);
    try {
      const text = await handleFileRead(file);
      const result = await importBookmarks(text);
      notify(`Imported ${result.created} bookmark(s) as unmigrated comic(s).`);
    } catch (error) {
      notify((error as Error).message || 'Failed to import bookmarks', 'error');
    } finally {
      setImportingBookmarks(false);
    }
  };

  const progress = (
    <CircularProgress size={20} sx={{ color: 'white', mr: 1 }} />
  );

  const handleDropzoneClick = (handler: (file: File) => void) => {
    void pickJsonFile().then((file) => {
      if (file) void handler(file);
    });
  };

  const createRestoreDropzone = () => (
    <PyrenzDropzone
      sx={{
        width: '100%',
        minHeight: { xs: 80, sm: 120 },
        opacity: restoreDragOver ? 0.8 : 1,
        borderColor: restoreDragOver ? 'rgba(174,228,255,0.8)' : undefined,
        outline: 'none',
        '&:focus': { outline: 'none' },
        '&:focus-visible': { outline: 'none' },
        p: { xs: 2, sm: 3 },
      }}
      onDragEnter={(e) => { e.preventDefault(); setRestoreDragOver(true); }}
      onDragOver={(e) => { e.preventDefault(); setRestoreDragOver(true); }}
      onDragLeave={(e) => { e.preventDefault(); setRestoreDragOver(false); }}
      onDrop={(e) => {
        e.preventDefault();
        setRestoreDragOver(false);
        const file = e.dataTransfer.files?.[0];
        if (file) void handleRestore(file);
      }}
      onClick={() => handleDropzoneClick(handleRestore)}
    >
      <Typography variant="body2" sx={{ color: theme.palette.text.secondary, fontWeight: 500, textAlign: 'center', width: '100%' }}>
        {restoreDragOver ? 'Drop backup JSON here' : 'Drop or tap to choose backup JSON'}
      </Typography>
    </PyrenzDropzone>
  );

  const createImportDropzone = () => (
    <PyrenzDropzone
      sx={{
        width: '100%',
        minHeight: { xs: 80, sm: 120 },
        opacity: importDragOver ? 0.8 : 1,
        borderColor: importDragOver ? 'rgba(174,228,255,0.8)' : undefined,
        outline: 'none',
        '&:focus': { outline: 'none' },
        '&:focus-visible': { outline: 'none' },
        p: { xs: 2, sm: 3 },
      }}
      onDragEnter={(e) => { e.preventDefault(); setImportDragOver(true); }}
      onDragOver={(e) => { e.preventDefault(); setImportDragOver(true); }}
      onDragLeave={(e) => { e.preventDefault(); setImportDragOver(false); }}
      onDrop={(e) => {
        e.preventDefault();
        setImportDragOver(false);
        const file = e.dataTransfer.files?.[0];
        if (file) void handleImportManga(file);
      }}
      onClick={() => handleDropzoneClick(handleImportManga)}
    >
      <Typography variant="body2" sx={{ color: theme.palette.text.secondary, fontWeight: 500, textAlign: 'center', width: '100%' }}>
        {importDragOver ? 'Drop JSON here' : 'Drop or tap to choose JSON'}
      </Typography>
    </PyrenzDropzone>
  );

  const createImportBookmarksDropzone = () => (
    <PyrenzDropzone
      sx={{
        width: '100%',
        minHeight: { xs: 80, sm: 120 },
        opacity: bookmarkDragOver ? 0.8 : 1,
        borderColor: bookmarkDragOver ? 'rgba(174,228,255,0.8)' : undefined,
        outline: 'none',
        '&:focus': { outline: 'none' },
        '&:focus-visible': { outline: 'none' },
        p: { xs: 2, sm: 3 },
      }}
      onDragEnter={(e) => { e.preventDefault(); setBookmarkDragOver(true); }}
      onDragOver={(e) => { e.preventDefault(); setBookmarkDragOver(true); }}
      onDragLeave={(e) => { e.preventDefault(); setBookmarkDragOver(false); }}
      onDrop={(e) => {
        e.preventDefault();
        setBookmarkDragOver(false);
        const file = e.dataTransfer.files?.[0];
        if (file) {
          if (!file.name.toLowerCase().endsWith('.html')) {
            notify('Please choose a Netscape bookmarks HTML file (.html)', 'error');
            return;
          }
          void handleImportBookmarks(file);
        }
      }}
      onClick={() => {
        void pickHtmlFile().then((file) => {
          if (file) void handleImportBookmarks(file);
        });
      }}
    >
      <Typography variant="body2" sx={{ color: theme.palette.text.secondary, fontWeight: 500, textAlign: 'center', width: '100%' }}>
        {bookmarkDragOver ? 'Drop bookmarks HTML here' : 'Drop or tap to choose bookmarks HTML'}
      </Typography>
    </PyrenzDropzone>
  );

  return (
    <>
      <input
        ref={jsonInputRef}
        type="file"
        accept=".json,application/json"
        style={{ display: 'none' }}
        onChange={(e) => {
          const file = e.target.files?.[0] ?? null;
          e.target.value = '';
          const resolve = browserPickRef.current;
          browserPickRef.current = null;
          resolve?.(file);
        }}
      />
      <input
        ref={htmlInputRef}
        type="file"
        accept=".html,.htm,text/html"
        style={{ display: 'none' }}
        onChange={(e) => {
          const file = e.target.files?.[0] ?? null;
          e.target.value = '';
          const resolve = browserPickRef.current;
          browserPickRef.current = null;
          resolve?.(file);
        }}
      />
      <Box sx={{ mb: { xs: 1.5, sm: 3 } }}>
        <Tabs
          value={activeTab}
          onChange={(_e, value) => setActiveTab(value as any)}
          variant="scrollable"
          scrollButtons="auto"
          sx={{ borderBottom: `1px solid ${theme.palette.divider}`, mb: 2 }}
        >
          <Tab value="backup" label="Backup" icon={<CloudDownload fontSize="small" />} />
          <Tab value="restore" label="Restore" icon={<Restore fontSize="small" />} />
          <Tab value="import" label="Import" icon={<FileUpload fontSize="small" />} />
          <Tab value="migrate" label="Migrate" icon={<AutoFixHigh fontSize="small" />} />
        </Tabs>
      </Box>

      {activeTab === 'backup' && (
        <Paper
          elevation={0}
          sx={{
            p: { xs: 2, sm: 3 },
            mb: { xs: 2, sm: 3 },
            bgcolor: theme.palette.glass.main,
            backdropFilter: 'blur(18px) saturate(140%)',
            borderRadius: 2,
            border: `1px solid ${theme.palette.divider}`,
          }}
        >
          <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: { xs: 1, sm: 2 } }}>
            Backup
          </Typography>
          <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: { xs: 1.5, sm: 2 } }}>
            Choose what to include in the backup JSON file.
          </Typography>
          <Box sx={{ mb: { xs: 2, sm: 4 } }}>
            <List dense disablePadding>
              {CATEGORIES.map((cat) => (
                <ListItem
                  key={cat.key}
                  sx={{ mb: 0.5, borderRadius: 1, '&:hover': { bgcolor: theme.palette.action.hover } }}
                >
                  <ListItemButton
                    onClick={() => toggleCategory(cat.key)}
                    sx={{ py: { xs: 0.75, sm: 0.5 }, '&:hover': { bgcolor: 'transparent' } }}
                  >
                    <Checkbox
                      checked={selected[cat.key] ?? false}
                      sx={{ mr: { xs: 1, sm: 1.5 } }}
                      color="primary"
                    />
                    <ListItemText
                      primary={cat.label}
                      primaryTypographyProps={{
                        sx: { color: theme.palette.text.primary, fontWeight: 500, fontSize: { xs: '0.9rem', sm: '1rem' } },
                      }}
                    />
                  </ListItemButton>
                </ListItem>
              ))}
            </List>
          </Box>
          <Button
            variant="outlined"
            onClick={handleBackup}
            disabled={backupLoading}
            sx={{ minWidth: { xs: '100%', sm: 160 }, width: { xs: '100%', sm: 'auto' } }}
          >
            {backupLoading ? progress : 'Download Backup JSON'}
          </Button>
        </Paper>
      )}

      {activeTab === 'restore' && (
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
          <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: { xs: 1, sm: 2 } }}>
            Restore
          </Typography>
          <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: { xs: 1.5, sm: 2 } }}>
            Upload a previously exported WZREAD backup JSON file to restore sources, trackers,
            library, tags, tracked series, reading history and app settings.
          </Typography>
          {createRestoreDropzone()}
        </Paper>
      )}

      {activeTab === 'import' && (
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
          <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: { xs: 1, sm: 2 } }}>
            Import
          </Typography>
          <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: { xs: 1.5, sm: 2 } }}>
            Import a WZREAD backup JSON file or an external json. Comics imported without a source are
            stored as unmigrated. Run Auto-migrate to assign them to a source.
          </Typography>
          {createImportDropzone()}
        </Paper>
      )}

      {activeTab === 'migrate' && (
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
          <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: { xs: 1, sm: 2 } }}>
            Migrate
          </Typography>
          <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: { xs: 1.5, sm: 2 } }}>
            Migrate comics that have no extension assigned by matching them to an existing extension by exact
            ext_id, then by title. Matched comics are assigned that extension.
          </Typography>
          <Box sx={{ mb: { xs: 1.5, sm: 2 } }}>
            <Tabs
              value={migrateTab}
              onChange={(_e, value) => setMigrateTab(value as any)}
            >
              <Tab value="comic" label="Comic" />
              <Tab value="novel" label="Novel" />
              <Tab value="anime" label="Anime" />
            </Tabs>
          </Box>
          <Box sx={{ display: 'flex', gap: 1, mb: 3, flexDirection: { xs: 'column', sm: 'row' } }}>
            <Button
              variant="outlined"
              onClick={handleAutoMigrate}
              disabled={migrateLoading}
              sx={{ width: '100%', minWidth: { xs: '100%', sm: 'auto' } }}
            >
              {migrateLoading ? progress : 'Migrate'}
            </Button>
          </Box>
          <Box sx={{ mt: 3, pt: 2, borderTop: `1px solid ${theme.palette.divider}` }}>
            <Typography variant="h6" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1 }}>
              Import Bookmarks
            </Typography>
            <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: { xs: 1.5, sm: 2 } }}>
              Drop or tap to choose a Netscape bookmarks HTML file (&lt;!DOCTYPE NETSCAPE-Bookmark-file-1&gt;). Bookmarked manga URLs will be imported as unmigrated comics.
            </Typography>
            {createImportBookmarksDropzone()}
          </Box>
        </Paper>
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
    </>
  );
}
