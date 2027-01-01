import { useParams, useNavigate } from 'react-router-dom';
import { useTheme } from '@mui/material';
import { useState, useEffect, useRef } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  fetchDetailsBundle,
  fetchComicDetails,
  fetchComic,
  fetchTrackerStatus,
  anyTrackerConfigured,
  syncTrackedComic,
  postReadingHistory,
  setSetting,
  saveComic,
  deleteComic,
  fetchNovelChapter,
} from '~/components';

export interface UseDetailsReturn {
  theme: ReturnType<typeof useTheme>;
  navigate: ReturnType<typeof useNavigate>;
  queryClient: ReturnType<typeof useQueryClient>;
  extensionId: string | undefined;
  id: string | undefined;
  snackbar: { open: boolean; message: string; severity: 'success' | 'error' };
  setSnackbar: (val: { open: boolean; message: string; severity: 'success' | 'error' }) => void;
  isSaving: boolean;
  setIsSaving: (val: boolean) => void;
  savedComicId: number | null;
  setSavedComicId: (val: number | null) => void;
  trackingModalOpen: boolean;
  setTrackingModalOpen: (val: boolean) => void;
  chapterLocks: Record<string, boolean>;
  fetchedChapterKeys: React.RefObject<Set<string>>;
  detailsBundle: any;
  comicDetails: any;
  isLoading: boolean;
  comicDetailsError: any;
  sourceExtensions: any;
  sources: any[] | undefined;
  mangaData: any;
  error: Error | null;
  existingComic: any;
  readingHistory: any;
  trackerStatus: any;
  trackedInfo: any;
  tags: any[];
  activeSource: any;
  isTracking: boolean;
  isInLibrary: boolean;
  extensionInfo: any;
  handleChapterClick: (chapter: any) => Promise<void>;
  handleOpenTracking: () => Promise<void>;
  handleSaveTracking: () => Promise<void>;
  closeSnackbar: () => void;
  handleAddToLibrary: (tag: any | null) => Promise<void>;
  handleRemoveFromLibrary: () => Promise<void>;
  getChapterStatus: (chapter: any) => { read: boolean; page_number: number | undefined };
  chaptersWithStatus: any[];
  chapterPage: number;
  setChapterPage: (page: number) => void;
  chapterSort: 'asc' | 'desc';
  setChapterSort: (sort: 'asc' | 'desc') => void;
  chapterPerPage: number;
  chapterTotal: number;
  hasMoreChapters: boolean;
}

export function useDetails(): UseDetailsReturn {
  const theme = useTheme();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { extensionId, id: routeId } = useParams<{ extensionId: string; id: string }>();
  let id = routeId;
  if (id && id.startsWith('lib:/') && !id.startsWith('lib://')) {
    id = `lib://${id.slice(5)}`;
  }

  const [snackbar, setSnackbar] = useState<{ open: boolean; message: string; severity: 'success' | 'error' }>({
    open: false,
    message: '',
    severity: 'success',
  });
  const [isSaving, setIsSaving] = useState(false);
  const [savedComicId, setSavedComicId] = useState<number | null>(null);
  const [trackingModalOpen, setTrackingModalOpen] = useState(false);
  const [chapterLocks, setChapterLocks] = useState<Record<string, boolean>>({});
  const fetchedChapterKeys = useRef<Set<string>>(new Set());
  const [chapterPage, setChapterPage] = useState(1);
  const [chapterSort, setChapterSort] = useState<'asc' | 'desc'>('desc');
  const chapterPerPage = 100;

  useEffect(() => {
    setChapterPage(1);
    setChapterSort('desc');
    setChapterLocks({});
    fetchedChapterKeys.current.clear();
  }, [extensionId, id]);

  const { data: detailsBundle } = useQuery({
    queryKey: ['detailsBundle', extensionId, id],
    queryFn: () => fetchDetailsBundle(extensionId || '', id || ''),
    enabled: !!extensionId && !!id,
    staleTime: 5 * 60 * 1000,
  });

  const { data: comicDetails, isLoading, error: comicDetailsError } = useQuery({
    queryKey: ['comicDetails', extensionId, id, chapterPage, chapterSort],
    queryFn: () =>
      fetchComicDetails(extensionId || '', id || '', true, {
        page: chapterPage,
        perPage: chapterPerPage,
        sort: chapterSort,
      }),
    enabled: !!extensionId && !!id,
    staleTime: 5 * 60 * 1000,
    placeholderData: (previous, previousQuery) => {
      const key = previousQuery?.queryKey;
      return key?.[1] === extensionId && key?.[2] === id ? previous : undefined;
    },
  });

  const sourceExtensions = detailsBundle?.sourceExtensions;
  const sources = detailsBundle?.sources;
  const mangaData = comicDetails?.manga;
  const error =
    comicDetailsError ??
    (mangaData?.error ? new Error(mangaData.error) : null);
  const existingComic = comicDetails?.comic ?? null;
  const readingHistory = detailsBundle?.readingHistory;
  const trackerStatus = detailsBundle?.trackerStatus;
  const trackedInfo = detailsBundle?.trackedInfo;
  const tags = detailsBundle?.tags ?? [];

  const activeSource = sources?.find((s: any) => s.is_active == 1);

  const isTracking = anyTrackerConfigured(trackerStatus);

  useEffect(() => {
    const kind = (sourceExtensions?.extensions?.find(
      (ext: any) => ext.id?.toLowerCase() === extensionId?.toLowerCase()
    ) as any)?.kind;
    const isNovelKind =
      String(kind || '').toLowerCase() === 'novel' ||
      String(mangaData?.type || '').toLowerCase() === 'novel';
    if (!isNovelKind) return;
    const chapters = mangaData?.chapters;
    if (!chapters || chapters.length === 0) return;
    if (!extensionId || !id) return;
    const targets = chapters.filter((chapter: any) => {
      if (chapter.is_locked !== undefined) return false;
      const key = chapter.slug || `${chapter.number}`;
      if (fetchedChapterKeys.current.has(key)) return false;
      fetchedChapterKeys.current.add(key);
      return true;
    });
    if (targets.length === 0) return;
    Promise.all(
      targets.map(async (chapter: any) => {
        const key = chapter.slug || `${chapter.number}`;
        try {
          const data = await fetchNovelChapter(extensionId, id, key);
          return [key, data?.is_locked === true] as [string, boolean];
        } catch {
          return [key, false] as [string, boolean];
        }
      })
    ).then((entries) => {
      setChapterLocks((prev) => ({ ...prev, ...Object.fromEntries(entries) }));
    });
  }, [mangaData, extensionId, id, sourceExtensions]);

  useEffect(() => {
    if (existingComic) {
      setSavedComicId(existingComic.id);
    }
  }, [existingComic]);

  const extensionInfo = sourceExtensions?.extensions?.find(
    (ext: any) => ext.id?.toLowerCase() === extensionId?.toLowerCase()
  );

  const handleChapterClick = async (chapter: any) => {
    const chapterNumber = chapter.number || chapter.chapterNumber || chapter.id;

    if (!extensionId || !id) {
      console.error('Missing extensionId or id');
      setSnackbar({
        open: true,
        message: 'Missing comic information',
        severity: 'error',
      });
      return;
    }

    // Locked chapters cannot be opened/read.
    if (chapter.is_locked) return;

    if (!chapterNumber) {
      console.error('Missing chapter number');
      setSnackbar({
        open: true,
        message: 'Invalid chapter data',
        severity: 'error',
      });
      return;
    }

    try {
      const chapterSlug = chapter.slug || `${chapterNumber}`;
      const title = mangaData?.title || 'Unknown Comic';

      await postReadingHistory({
        extension_id: extensionId,
        id: id,
        chapter_number: parseInt(chapterNumber),
        chapter_slug: chapterSlug,
        title: title,
        page_number: 1,
        cover: mangaData?.cover || undefined,
      });

      queryClient.invalidateQueries({ queryKey: ['detailsBundle', extensionId, id] });
      navigate(`/chapter/${encodeURIComponent(extensionId || '')}/${encodeURIComponent(id || '')}/${encodeURIComponent(chapterNumber)}`);
    } catch (err) {
      console.error('Failed to save reading history:', err);
      setSnackbar({
        open: true,
        message: 'Failed to save progress, but continuing to chapter',
        severity: 'error',
      });
      navigate(`/chapter/${encodeURIComponent(extensionId || '')}/${encodeURIComponent(id || '')}/${encodeURIComponent(chapterNumber)}`);
    }
  };

  const handleOpenTracking = async () => {
    if (!mangaData || !extensionInfo) {
      setSnackbar({
        open: true,
        message: 'Cannot track: missing comic data',
        severity: 'error',
      });
      return;
    }

    if (!activeSource) {
      setSnackbar({
        open: true,
        message: 'No active source found. Please add a source first.',
        severity: 'error',
      });
      return;
    }

    try {
      const tracker = await fetchTrackerStatus();
      if (!anyTrackerConfigured(tracker)) {
        const name = tracker.trackers?.[0]?.name;
        setSnackbar({
          open: true,
          message: name
            ? `${name} is not configured. Please set it in Settings > Downloads & Backup > Tracker.`
            : 'No tracker is configured. Please set one in Settings > Downloads & Backup > Tracker.',
          severity: 'error',
        });
        return;
      }

      setTrackingModalOpen(true);
    } catch (err) {
      console.error('Tracking error:', err);
      setSnackbar({
        open: true,
        message: 'Failed to open tracking',
        severity: 'error',
      });
    }
  };

  const handleSaveTracking = async () => {
    if (!mangaData || !extensionId || !id) return;

    try {
      await setSetting('tracked_manga_' + extensionId + '_' + id, {
        extension_id: extensionId,
        id: id,
        title: mangaData.title,
        tracked_at: new Date().toISOString(),
      });

      const synced = await syncTrackedComic({
        extension_id: extensionId,
        id: id,
        title: mangaData.title,
      });
      await queryClient.invalidateQueries({ queryKey: ['detailsBundle', extensionId, id] });

      setTrackingModalOpen(false);
      const latest = synced?.latest_chapter ?? synced?.total_chapters;
      setSnackbar({
        open: true,
        message: `Comic added to tracking${latest != null ? ` — latest chapter ${latest}` : ''}${synced?.days_since_update != null ? ` (updated ${synced.days_since_update}d ago)` : ''}`,
        severity: 'success',
      });
    } catch (err) {
      console.error('Save tracking error:', err);
      setSnackbar({
        open: true,
        message: typeof err === 'string' ? err : (err as Error)?.message || 'Failed to save tracking',
        severity: 'error',
      });
    }
  };

  const closeSnackbar = () => {
    setSnackbar({ ...snackbar, open: false });
  };

  const handleAddToLibrary = async (tag: any | null) => {
    if (!mangaData || !extensionInfo) {
      setSnackbar({
        open: true,
        message: 'Cannot save: missing comic data',
        severity: 'error',
      });
      return;
    }

    if (!activeSource) {
      setSnackbar({
        open: true,
        message: 'No active source found. Please add a source first.',
        severity: 'error',
      });
      return;
    }

    const comicDetailsKey = ['comicDetails', extensionId, id, chapterPage, chapterSort] as const;
    const previousDetails = queryClient.getQueryData<any>(comicDetailsKey);
    try {
      setIsSaving(true);
      const chapterList: any[] = mangaData.chapters || [];
      let latestChapter: number | null =
        mangaData.latest_chapter != null && Number.isFinite(Number(mangaData.latest_chapter))
          ? Number(mangaData.latest_chapter)
          : null;
      let latestChapterDate: string | null = mangaData.latest_chapter_date || null;
      if (latestChapter === null) {
        for (const chapter of chapterList) {
          const n = parseFloat(chapter.number ?? chapter.chapter ?? chapter.id);
          if (!isNaN(n) && (latestChapter === null || n > latestChapter)) {
            latestChapter = n;
            latestChapterDate =
              chapter.date || chapter.release_date || chapter.published_at || chapter.chapter_date || null;
          }
        }
      }
      queryClient.setQueryData(comicDetailsKey, (old: any) => ({
        ...(old ?? {}),
        comic: {
          ...(old?.comic ?? {}),
          id: old?.comic?.id ?? -1,
          extension_id: extensionId || '',
          ext_id: id || '',
          slug: mangaData.slug || mangaData.id || id || '',
          title: mangaData.title || 'Untitled',
          author: mangaData.author || null,
          description: mangaData.description || null,
          cover: mangaData.cover || null,
          status: mangaData.status || mangaData.publication_status || null,
          tag_id: tag?.id ?? old?.comic?.tag_id ?? null,
          latest_chapter:
            latestChapter != null ? Math.floor(latestChapter) : (old?.comic?.latest_chapter ?? null),
          latest_chapter_date: latestChapterDate ?? old?.comic?.latest_chapter_date ?? null,
          favorite: old?.comic?.favorite ?? false,
        },
      }));
      await saveComic({
        extension_id: extensionId || '',
        id: id || '',
        slug: mangaData.slug || mangaData.id || id || '',
        title: mangaData.title || 'Untitled',
        alt_title: mangaData.alt_title ?? mangaData.altTitle ?? '',
        author: mangaData.author || '',
        description: mangaData.description || '',
        cover: mangaData.cover || '',
        status: mangaData.status || mangaData.publication_status || '',
        type: mangaData.type || '',
        tag_id: tag?.id,
        latest_chapter: latestChapter != null ? Math.floor(latestChapter) : null,
        latest_chapter_date: latestChapterDate,
      });

      const savedComic = await fetchComic(extensionId || '', id || '');
      if (savedComic) {
        setSavedComicId(savedComic.id);
        queryClient.setQueryData(comicDetailsKey, (old: any) =>
          old ? { ...old, comic: savedComic } : old,
        );
      }

      setSnackbar({
        open: true,
        message: tag ? `Comic saved with tag "${tag.name}"!` : 'Comic saved to library!',
        severity: 'success',
      });

      queryClient.invalidateQueries({ queryKey: ['comicsWithTags'] });
      queryClient.invalidateQueries({ queryKey: ['comics'] });
      queryClient.invalidateQueries({ queryKey: ['latestUpdates'] });
    } catch (err) {
      queryClient.setQueryData(comicDetailsKey, previousDetails);
      console.error('Save error:', err);
      setSnackbar({
        open: true,
        message: (err as Error).message || 'Failed to save comic',
        severity: 'error',
      });
    } finally {
      setIsSaving(false);
    }
  };

  const handleRemoveFromLibrary = async () => {
    if (!existingComic) return;
    const comicDetailsKey = ['comicDetails', extensionId, id, chapterPage, chapterSort] as const;
    const previousDetails = queryClient.getQueryData<any>(comicDetailsKey);
    const previousSavedId = savedComicId;
    setSavedComicId(null);
    queryClient.setQueryData(comicDetailsKey, (old: any) =>
      old ? { ...old, comic: null } : old,
    );
    try {
      await deleteComic(existingComic.id);
      setSnackbar({
        open: true,
        message: 'Removed from library',
        severity: 'success',
      });
      queryClient.invalidateQueries({ queryKey: ['comicsWithTags'] });
      queryClient.invalidateQueries({ queryKey: ['comics'] });
      queryClient.invalidateQueries({ queryKey: ['latestUpdates'] });
    } catch (err) {
      queryClient.setQueryData(comicDetailsKey, previousDetails);
      setSavedComicId(previousSavedId);
      console.error('Remove error:', err);
      setSnackbar({
        open: true,
        message: (err as Error).message || 'Failed to remove from library',
        severity: 'error',
      });
    }
  };

  const getChapterStatus = (chapter: any): { read: boolean; page_number: number | undefined } => {
    if (!readingHistory?.history) return { read: false, page_number: undefined };
    const key = chapter.slug || `${chapter.number}`;
    const entry =
      readingHistory.history[key] ||
      readingHistory.history[`chapter-${key}`] ||
      readingHistory.history[String(chapter.number)] ||
      readingHistory.history[`chapter-${chapter.number}`];
    if (!entry) return { read: false, page_number: undefined };
    return {
      read: true,
      page_number: entry.page_number,
    };
  };

  const chaptersWithStatus: any[] = (mangaData?.chapters ?? []).map((chapter: any) => {
    const status = getChapterStatus(chapter);
    const key = chapter.slug || `${chapter.number}`;
    return {
      ...chapter,
      id: chapter.number || chapter.id,
      read: status.read,
      // Chapter lock status: from source data or the per-chapter lookup.
      is_locked: chapter.is_locked === true || chapterLocks[key] === true,
    };
  });
  const chapterTotal = Number(mangaData?.chapter_total ?? mangaData?.chapters?.length ?? 0);
  const hasMoreChapters = mangaData?.has_more_chapters === true;

  return {
    theme,
    navigate,
    queryClient,
    extensionId,
    id,
    snackbar,
    setSnackbar,
    isSaving,
    setIsSaving,
    savedComicId,
    setSavedComicId,
    trackingModalOpen,
    setTrackingModalOpen,
    chapterLocks,
    fetchedChapterKeys,
    detailsBundle,
    comicDetails,
    isLoading,
    comicDetailsError,
    sourceExtensions,
    sources,
    mangaData,
    error,
    existingComic,
    readingHistory,
    trackerStatus,
    trackedInfo,
    tags,
    activeSource,
    isTracking,
    isInLibrary: !!existingComic,
    extensionInfo,
    handleChapterClick,
    handleOpenTracking,
    handleSaveTracking,
    closeSnackbar,
    handleAddToLibrary,
    handleRemoveFromLibrary,
    getChapterStatus,
    chaptersWithStatus,
    chapterPage,
    setChapterPage,
    chapterSort,
    setChapterSort,
    chapterPerPage,
    chapterTotal,
    hasMoreChapters,
  };
}
