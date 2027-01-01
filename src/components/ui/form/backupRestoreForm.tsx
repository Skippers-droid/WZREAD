import { useState, useEffect, useRef, useMemo } from 'react';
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
  Chip,
} from '@mui/material';
import {
  CloudDownload,
  Restore,
  FileUpload,
  AutoFixHigh,
  ArrowForward,
  SwapHoriz,
  CheckCircle,
  ErrorOutline,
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
  importTachibk,
  importTachibkFile,
  autoMigrate,
  importBookmarks,
  assignUnmigratedComic,
  fetchSourceExtensions,
  UnmigratedComics,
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
  const [migrateResult, setMigrateResult] = useState<any>(null);
  const [extNameMap, setExtNameMap] = useState<Map<string, string>>(new Map());
  const [restoreDragOver, setRestoreDragOver] = useState(false);
  const [importDragOver, setImportDragOver] = useState(false);
  const [snackbar, setSnackbar] = useState<{
    open: boolean;
    message: string;
    severity: 'success' | 'error';
  }>({ open: false, message: '', severity: 'success' });
  const [activeTab, setActiveTab] = useState<'backup' | 'restore' | 'import' | 'migrate'>('backup');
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

  const isTachibkFile = (file: File): boolean => {
    const name = file.name.toLowerCase();
    return (
      name.endsWith('.tachibk') ||
      name.endsWith('.tachibk.gz') ||
      name.endsWith('.gz') ||
      file.type === 'application/gzip'
    );
  };

  const handleFileReadBase64 = (file: File): Promise<string> =>
    new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const result = reader.result as string;
        const index = result.indexOf(',');
        resolve(index >= 0 ? result.slice(index + 1) : result);
      };
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(file);
    });

  const importAnyBackup = async (file: File): Promise<void> => {
    if (isTachibkFile(file)) {
      const result = isTauriRuntime()
        ? await importTachibk(await handleFileReadBase64(file))
        : await importTachibkFile(file);
      notify(
        `Imported ${result.created.length} manga from Mihon/Tachiyomi backup as unmigrated. Run Auto-migrate to assign sources.`,
      );
      return;
    }
    const text = await handleFileRead(file);
    const data = JSON.parse(text);
    const result = await importBackupManga(data);
    notify(
      `Imported ${result.created.length} comic(s) as unmigrated. Use Auto-migrate to assign sources.`,
    );
  };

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
        filters: [
          { name: 'Backup', extensions: ['json', 'tachibk', 'gz'] },
        ],
      });
      if (!picked || Array.isArray(picked)) return null;
      const name = picked.split(/[\\/]/).pop() || 'backup.json';
      if (name.toLowerCase().endsWith('.tachibk') || name.toLowerCase().endsWith('.gz')) {
        const base64 = await invoke<string>('read_file_base64', { path: picked });
        const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
        return new File([bytes], name, { type: 'application/octet-stream' });
      }
      const text = await invoke<string>('read_text_file', { path: picked });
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
      await importAnyBackup(file);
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
        const lowerPath = path.toLowerCase();
        const isBinaryDrop =
          lowerPath.endsWith('.tachibk') || lowerPath.endsWith('.gz');
        if (isBinaryDrop && activeTab !== 'import') {
          notify('Mihon/Tachiyomi backups can only be imported, not restored.', 'error');
          return;
        }
        const readPromise: Promise<string> = isBinaryDrop
          ? invoke<string>('read_file_base64', { path })
          : invoke<string>('read_text_file', { path });
        void readPromise
          .then((content) => {
            const name = path.split(/[\\/]/).pop() || (isBinaryDrop ? 'backup.tachibk' : 'backup.json');
            if (lowerPath.endsWith('.html')) {
              void handleImportBookmarks(new File([content], name, { type: 'text/html' }));
              return;
            }
            if (isBinaryDrop) {
              const bytes = Uint8Array.from(atob(content), (c) => c.charCodeAt(0));
              void handleImportManga(new File([bytes], name, { type: 'application/octet-stream' }));
              return;
            }
            void handler(new File([content], name, { type: 'application/json' }));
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
      setMigrateResult(result);
      const autoAssigned = result?.auto_assigned ?? 0;
      const needsChoice = result?.needs_choice ?? 0;
      const total = result?.total ?? 0;
      const migrated = result?.migrated ?? [];
      const mangabakaMatched = result?.mangabaka_matched ?? 0;
      const mangabakaSearched = result?.mangabaka_searched ?? 0;

      const notMigrated = migrated.filter((m: any) => m.migrated === false);
      const noMatchCount = notMigrated.filter((m: any) => !m.needs_choice).length;

      let message = `Auto-migrated ${autoAssigned} of ${total} comic(s).`;
      if (mangabakaSearched > 0) {
        message += ` Checked ${mangabakaSearched} against mangabaka, matched ${mangabakaMatched}.`;
      }
      if (noMatchCount > 0 && mangabakaSearched >= 200) {
        message += ` Run auto-migrate again to check the next batch.`;
      }
      if (noMatchCount > 0 && mangabakaSearched < 200) {
        message += ` ${noMatchCount} comic(s) have no matching source. Please check if you have the extension installed.`;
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

  // Extension display-name lookup for conflict candidates.
  useEffect(() => {
    let active = true;
    fetchSourceExtensions(1, 500)
      .then((res: any) => {
        if (!active) return;
        const exts = Array.isArray(res?.extensions) ? res.extensions : [];
        const map = new Map<string, string>();
        for (const e of exts) {
          if (!e?.id || !e?.name) continue;
          const id = String(e.id).toLowerCase();
          map.set(id, String(e.name));
          const bare = id.replace(/^(tachiyomi|mihon):/, '');
          if (bare && bare !== id) map.set(bare, String(e.name));
        }
        // mangabaka tracker-backed entries get a friendly name too.
        map.set('mangabaka', 'MangaBaka');
        setExtNameMap(map);
      })
      .catch(() => {});
    return () => { active = false; };
  }, []);

  const handleAssignConflict = async (comicId: number, extensionId: string) => {
    try {
      await assignUnmigratedComic(comicId, extensionId);
      setMigrateResult((prev: any) => {
        const migrated = (prev?.migrated ?? []).map((m: any) =>
          m.id === comicId
            ? { ...m, migrated: true, extension_id: extensionId, conflict: false, needs_choice: false, assigned_manually: true }
            : m,
        );
        return prev ? { ...prev, migrated } : prev;
      });
      notify('Comic assigned to the selected extension.');
    } catch (error) {
      notify((error as Error).message || 'Failed to assign comic', 'error');
    }
  };

  const migrateGroups = useMemo(() => {
    const list: any[] = migrateResult?.migrated ?? [];
    return {
      migrated: list.filter((m: any) => m.migrated === true && !m.conflict),
      conflicts: list.filter((m: any) => m.conflict || m.needs_choice),
      failed: list.filter((m: any) => m.migrated === false && !m.needs_choice && !m.conflict),
    };
  }, [migrateResult]);

  const extLabel = (id: string | null | undefined): string => {
    const key = String(id ?? '').toLowerCase();
    return extNameMap.get(key) ?? String(id ?? '');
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
        {importDragOver ? 'Drop JSON or .tachibk here' : 'Drop or tap to choose JSON or .tachibk'}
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
        accept=".json,.tachibk,.gz,application/json,application/octet-stream"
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
            Import a WZREAD backup JSON, a Mihon/Tachiyomi .tachibk backup, an external JSON, or bookmarks HTML.
            Comics imported without a source are stored as unmigrated. Run Auto-migrate to
            assign them to a source.
          </Typography>
          {createImportDropzone()}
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
            Assign comics that have no extension by matching their title against every installed source.
            Matched comics are assigned automatically. Titles found on multiple extensions are listed
            below as conflicts for you to choose from.
          </Typography>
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

          {migrateResult && (
            <Box sx={{ mt: 3, pt: 2, borderTop: `1px solid ${theme.palette.divider}` }}>
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 1, flexWrap: 'wrap' }}>
                <Typography variant="h6" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
                  Results
                </Typography>
                <Chip
                  label={`${migrateGroups.migrated.length} migrated`}
                  size="small"
                  color="success"
                  sx={{ fontSize: '0.7rem', height: 20 }}
                />
                <Chip
                  label={`${migrateGroups.conflicts.length} conflict${migrateGroups.conflicts.length === 1 ? '' : 's'}`}
                  size="small"
                  color="warning"
                  sx={{ fontSize: '0.7rem', height: 20 }}
                />
                <Chip
                  label={`${migrateGroups.failed.length} no match`}
                  size="small"
                  color="error"
                  sx={{ fontSize: '0.7rem', height: 20 }}
                />
              </Box>

              {migrateGroups.migrated.length > 0 && (
                <Box sx={{ mb: 2 }}>
                  <Typography variant="subtitle2" sx={{ color: theme.palette.text.secondary, mb: 0.5 }}>
                    Migrated
                  </Typography>
                  <List disablePadding dense>
                    {migrateGroups.migrated.map((m: any) => (
                      <ListItem key={m.id} disableGutters sx={{ py: 0.25 }}>
                        <ListItemButton sx={{ px: 1, borderRadius: 1 }} disableRipple>
                          <CheckCircle color="success" sx={{ mr: 1, fontSize: '1rem' }} />
                          <ListItemText
                            primary={m.title}
                            primaryTypographyProps={{ sx: { color: theme.palette.text.primary, fontSize: '0.9rem' } }}
                            secondary={`${extLabel(m.extension_id)} · ${m.ext_id ?? m.slug ?? ''}`}
                            secondaryTypographyProps={{ sx: { color: theme.palette.text.secondary, fontSize: '0.75rem' } }}
                          />
                        </ListItemButton>
                      </ListItem>
                    ))}
                  </List>
                </Box>
              )}

              {migrateGroups.failed.length > 0 && (
                <Box sx={{ mb: 2 }}>
                  <Typography variant="subtitle2" sx={{ color: theme.palette.text.secondary, mb: 0.5 }}>
                    No matching source
                  </Typography>
                  <List disablePadding dense>
                    {migrateGroups.failed.map((m: any) => (
                      <ListItem key={m.id} disableGutters sx={{ py: 0.25 }}>
                        <ListItemButton sx={{ px: 1, borderRadius: 1 }} disableRipple>
                          <ErrorOutline color="error" sx={{ mr: 1, fontSize: '1rem' }} />
                          <ListItemText
                            primary={m.title}
                            primaryTypographyProps={{ sx: { color: theme.palette.text.primary, fontSize: '0.9rem' } }}
                            secondary={m.reason ?? 'No matching source found'}
                            secondaryTypographyProps={{ sx: { color: theme.palette.text.secondary, fontSize: '0.75rem' } }}
                          />
                        </ListItemButton>
                      </ListItem>
                    ))}
                  </List>
                </Box>
              )}

              {migrateGroups.conflicts.length > 0 && (
                <Box>
                  <Typography variant="subtitle2" sx={{ color: theme.palette.warning.main, mb: 0.5 }}>
                    Conflicting titles — pick an extension
                  </Typography>
                  <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1 }}>
                    {migrateGroups.conflicts.map((m: any) => {
                      const candidates: string[] = Array.isArray(m.candidate_extensions)
                        ? m.candidate_extensions
                        : m.candidate_extensions
                          ? [m.candidate_extensions]
                          : [];
                      const hasConflictState = m.conflict === true || candidates.length > 1;
                      return (
                        <Paper
                          key={m.id}
                          elevation={0}
                          variant="outlined"
                          sx={{
                            p: 1,
                            borderColor: theme.palette.warning.main,
                            bgcolor: `${theme.palette.warning.main}0a`,
                            borderRadius: 1,
                          }}
                        >
                          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 0.5 }}>
                            <SwapHoriz color="warning" sx={{ fontSize: '1rem' }} />
                            <Typography variant="body2" sx={{ color: theme.palette.text.primary, fontWeight: 600, flex: 1, minWidth: 0 }}>
                              {m.title}
                            </Typography>
                            {hasConflictState && (
                              <Chip
                                label="Conflict"
                                size="small"
                                color="warning"
                                sx={{ fontSize: '0.65rem', height: 18 }}
                              />
                            )}
                          </Box>
                          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
                            {candidates.length > 0 ? (
                              candidates.map((cand: string, idx: number) => (
                                <Box key={cand} sx={{ display: 'flex', alignItems: 'center', gap: 0.5 }}>
                                  {idx > 0 && <ArrowForward color="disabled" sx={{ fontSize: '0.9rem' }} />}
                                  <Button
                                    size="small"
                                    variant="outlined"
                                    onClick={() => handleAssignConflict(m.id, cand)}
                                    sx={{
                                      color: theme.palette.text.primary,
                                      borderColor: theme.palette.divider,
                                      textTransform: 'none',
                                      fontSize: '0.75rem',
                                      '&:hover': { borderColor: theme.palette.primary.main, color: theme.palette.primary.main },
                                    }}
                                  >
                                    {extLabel(cand)}
                                  </Button>
                                </Box>
                              ))
                            ) : (
                              <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                                No candidate extension found for this title.
                              </Typography>
                            )}
                          </Box>
                        </Paper>
                      );
                    })}
                  </Box>
                </Box>
              )}
            </Box>
          )}
          <Box sx={{ mt: 3 }}>
            <UnmigratedComics />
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
