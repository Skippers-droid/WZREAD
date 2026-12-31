import { Box, Typography, CssBaseline, Paper, Button, ToggleButton, ToggleButtonGroup, Skeleton, useTheme } from '@mui/material';
import { useNavigate } from 'react-router-dom';
import { ComicCard, fetchLibraryComics, parseLibraryComics, fetchTags, getReadingHistory, SearchModal } from '~/components';
import { useState, useMemo, useEffect } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { invoke } from '@tauri-apps/api/core';
import { subscribeAppEvents } from '~/components/service/hooks/events/useAppEvents';
import { fetchAllSettings } from '~/components/service/hooks/settings/useSettings';
import { MediaRow } from '~/components/ui/layout/home/MediaRow';
import { ThemeSlot } from '~/components/ui/theme/ThemeSlot';

type Category = 'comic' | 'novel' | 'anime';

function historyCardItems(raw: any[]): { card: any; to: string }[] {
  const sorted = [...raw].sort((a, b) => {
    const aTime = new Date(a?.last_read?.read_at ?? a?.updated_at ?? 0).getTime();
    const bTime = new Date(b?.last_read?.read_at ?? b?.updated_at ?? 0).getTime();
    return bTime - aTime;
  });
  const seen = new Set<string>();
  const out: { card: any; to: string }[] = [];
  for (const item of sorted) {
    const read =
      item?.last_read ??
      (item?.history && typeof item.history === 'object'
        ? Object.values(item.history)[0]
        : null);
    if (!read) continue;
    const ext = String(item.extension_id ?? '');
    const extId = String(item.ext_id ?? '');
    const title = String(item.comic_title || item.title || read.title || 'Untitled');
    const key = extId
      ? `id:${extId}`
      : `title:${title.trim().toLowerCase()}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const chapter = String(read.chapter_number ?? '1');
    out.push({
      card: {
        title,
        cover: item.cover || read.cover || '',
        latest_chapter: chapter,
      },
      to: `/chapter/${encodeURIComponent(ext)}/${encodeURIComponent(extId)}/${encodeURIComponent(chapter)}`,
    });
    if (out.length >= 12) break;
  }
  return out;
}

function LibrarySkeletonCard() {
  return (
    <Box sx={{ minWidth: 0 }}>
      <Skeleton
        variant="rounded"
        sx={{ width: '100%', aspectRatio: '2 / 3', borderRadius: '12px', transform: 'none' }}
      />
      <Skeleton variant="text" sx={{ mt: 1, width: '90%', transform: 'none' }} />
      <Skeleton variant="text" sx={{ width: '55%', fontSize: '0.75rem', transform: 'none' }} />
    </Box>
  );
}

const CATEGORY_LABEL: Record<Category, string> = {
  comic: 'Comic',
  novel: 'Novel',
  anime: 'Anime',
};

const CATEGORY_PLURAL: Record<Category, string> = {
  comic: 'comics',
  novel: 'novels',
  anime: 'anime',
};

export function Library() {
  const theme = useTheme();
  const navigate = useNavigate();
  const [category, setCategory] = useState<Category>('comic');
  const [selectedTag, setSelectedTag] = useState<string | null>(null);
  const [searchSeed, setSearchSeed] = useState<{ query: string; kind: Category } | null>(null);

  const { data: tagsData } = useQuery({
    queryKey: ['tags'],
    queryFn: fetchTags,
    staleTime: 10 * 60 * 1000,
    gcTime: 60 * 60 * 1000,
  });

  const {
    data: libraryData,
    isLoading: libraryLoading,
    isError: libraryError,
    refetch: refetchLibrary,
  } = useQuery({
    queryKey: ['libraryComics'],
    queryFn: () => fetchLibraryComics(),
    staleTime: 2 * 60 * 1000,
    gcTime: 60 * 60 * 1000,
    refetchOnWindowFocus: true,
  });

  const queryClient = useQueryClient();

  useEffect(() => {
    return subscribeAppEvents((type, payload) => {
      if (type === 'library.updated') {
        const parsed = parseLibraryComics(payload);
        if (parsed) {
          queryClient.setQueryData(['libraryComics'], parsed);
        } else {
          void queryClient.invalidateQueries({ queryKey: ['libraryComics'] });
        }
      }
      if (type === 'save_comic' || type === 'created_tags' || type === 'comic_updated') {
        void queryClient.invalidateQueries({ queryKey: ['libraryComics'] });
        void queryClient.invalidateQueries({ queryKey: ['tags'] });
      }
    });
  }, [queryClient]);

  const {
    data: historyData,
    isError: historyError,
    refetch: refetchHistory,
  } = useQuery({
    queryKey: ['readingHistoryHome'],
    queryFn: () => getReadingHistory(),
    staleTime: 2 * 60 * 1000,
    gcTime: 60 * 60 * 1000,
  });

  const { data: settingsData } = useQuery({
    queryKey: ['allSettings'],
    queryFn: () => fetchAllSettings(),
    staleTime: 60 * 1000,
  });
  const hideLatest =
    settingsData?.hide_latest_comics === true || (settingsData?.hide_latest_comics as any) === 'true';
  const hideTrending =
    settingsData?.hide_trendings === true || (settingsData?.hide_trendings as any) === 'true';

  const latestQuery = useQuery({
    queryKey: ['mangabakaFeed', category, 'latest'],
    queryFn: () => invoke<any>('mangabaka_feed', { kind: category, section: 'latest', limit: 18 }),
    staleTime: 5 * 60 * 1000,
    gcTime: 30 * 60 * 1000,
    enabled: !hideLatest,
  });

  const trendingQuery = useQuery({
    queryKey: ['mangabakaFeed', category, 'trending'],
    queryFn: () => invoke<any>('mangabaka_feed', { kind: category, section: 'trending', limit: 18 }),
    staleTime: 5 * 60 * 1000,
    gcTime: 30 * 60 * 1000,
    enabled: !hideTrending,
  });

  const userTags: string[] = tagsData?.map((t: any) => t.name) ?? [];

  const matchesCategory = (item: any) => {
    const kind = String(item.kind ?? '').toLowerCase();
    const type = String(item.type ?? '').toLowerCase();
    if (kind) return kind === category;
    if (category === 'comic') return type === 'comic' || type === 'manga' || type === '' || type === 'manhwa' || type === 'manhua';
    if (category === 'novel') return type === 'novel' || type === 'light-novel';
    return type === category;
  };

  const latestItems: any[] = latestQuery.data?.items ?? [];
  const trendingItems: any[] = trendingQuery.data?.items ?? [];

  const libTags: string[] = (libraryData?.tags ?? []).filter((t: string) => t !== 'Latest' && t !== 'Trending');
  const libGroups: Record<string, any[]> = libraryData?.groups ?? {};
  const hasLibraryContent = libTags.length > 0;
  const seenLibraryIds = new Set<string>();
  const libraryItems: any[] = hasLibraryContent
    ? libTags.flatMap((tag) => libGroups[tag] ?? []).filter((item: any) => {
        const key = `${item.extension_id}:${item.ext_id}`;
        if (seenLibraryIds.has(key)) return false;
        seenLibraryIds.add(key);
        return true;
      })
    : [];
  const libComics: any[] = libraryItems.filter(matchesCategory);
  const visibleLibrary = selectedTag
    ? libComics.filter((item: any) => {
        const tagNames = (item.tags ?? []).map((t: any) => (typeof t === 'string' ? t : t?.name));
        return tagNames.includes(selectedTag);
      })
    : libComics;

  const continueItems = useMemo(() => historyCardItems(Array.isArray(historyData) ? historyData : []), [historyData]);

  const handleComicClick = (comic: any) => {
    navigate(`/details/${encodeURIComponent(comic.extension_id)}/${encodeURIComponent(comic.ext_id)}`);
  };

  const openCatalogSearch = (item: any) => {
    const query = String(item?.title ?? '').trim();
    if (!query) return;
    setSearchSeed({ query, kind: category });
  };

  const renderEmpty = (title: string) => (
    <Paper
      elevation={0}
      sx={{
        p: { xs: 2, sm: 3 },
        textAlign: 'center',
        bgcolor: theme.palette.background.paper,
        borderRadius: 2,
        border: `1px dashed ${theme.palette.divider}`,
      }}
    >
      <Typography variant="body1" sx={{ color: theme.palette.text.secondary, mb: 1 }}>
        {title}
      </Typography>
    </Paper>
  );

  return (
    <>
      <Box data-ui="page.library" sx={{ display: 'flex', minHeight: '100vh' }}>
        <CssBaseline />
        <Box
          component="main"
          sx={{
            flexGrow: 1,
            minWidth: 0,
            maxWidth: '100%',
            p: { xs: 2, sm: 4 },
            pt: { xs: 2, sm: 4 },
          }}
        >
          <Box data-ui="library.header" sx={{ mb: 4 }}>
            <Box
              sx={{
                display: 'flex',
                justifyContent: 'center',
                alignItems: 'center',
                gap: 3,
                mb: 1.5,
              }}
            >
              {(['comic', 'novel', 'anime'] as const).map((cat) => (
                <Button
                  key={cat}
                  variant="text"
                  onClick={() => setCategory(cat)}
                  sx={{
                    color: category === cat ? theme.palette.text.primary : theme.palette.text.secondary,
                    bgcolor: 'transparent',
                    fontSize: '1.5rem',
                    fontWeight: category === cat ? 700 : 400,
                    textTransform: 'none',
                    p: 0,
                    minWidth: 0,
                    '&:hover': { bgcolor: 'transparent', color: theme.palette.text.primary },
                  }}
                >
                  {CATEGORY_LABEL[cat]}
                </Button>
              ))}
            </Box>

            <ThemeSlot name="library.header" />
          </Box>

          <MediaRow
            title="Continue reading"
            items={continueItems}
            loading={false}
            error={historyError}
            onRetry={() => void refetchHistory()}
            renderCard={(item) => (
              <ComicCard
                comic={item.card}
                subtitle={`Ch. ${item.card.latest_chapter}`}
                onClick={() => navigate(item.to)}
              />
            )}
          />

          {!hideLatest ? (
            <MediaRow
              title={`Latest ${CATEGORY_PLURAL[category]}`}
              items={latestItems}
              loading={latestQuery.isLoading}
              error={latestQuery.isError}
              onRetry={() => void latestQuery.refetch()}
              renderCard={(item) => <ComicCard comic={item} onClick={() => openCatalogSearch(item)} />}
            />
          ) : null}

          {!hideTrending ? (
            <MediaRow
              title={`Trending ${CATEGORY_PLURAL[category]}`}
              items={trendingItems}
              loading={trendingQuery.isLoading}
              error={trendingQuery.isError}
              onRetry={() => void trendingQuery.refetch()}
              renderCard={(item) => <ComicCard comic={item} onClick={() => openCatalogSearch(item)} />}
            />
          ) : null}

          {hasLibraryContent && (
            <Box sx={{ mb: 4, width: '100%', minWidth: 0 }}>
              <Typography
                variant="h6"
                sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1.5, lineHeight: 1.3 }}
              >
                Your library
              </Typography>
              {userTags.length > 0 && (
                <ToggleButtonGroup
                  exclusive
                  value={selectedTag}
                  onChange={(_e, value) => setSelectedTag(value)}
                  sx={{
                    display: 'flex',
                    flexWrap: 'wrap',
                    justifyContent: 'center',
                    gap: 1,
                    mb: 2,
                    width: '100%',
                    '& .MuiToggleButtonGroup-grouped': {
                      border: `1px solid ${theme.palette.divider} !important`,
                      borderRadius: '18px !important',
                      ml: '0 !important',
                      px: 2,
                      py: 0.5,
                      fontSize: '0.8rem',
                      textTransform: 'none',
                      color: theme.palette.text.secondary,
                      backgroundColor: 'transparent',
                      transition: 'border-color 150ms ease, color 150ms ease, background-color 150ms ease',
                      '&:hover': {
                        borderColor: `${theme.palette.primary.main}88 !important`,
                        color: theme.palette.text.primary,
                        backgroundColor: `${theme.palette.primary.main}0d`,
                      },
                      '&.Mui-selected': {
                        backgroundColor: `${theme.palette.primary.main}1a`,
                        borderColor: `${theme.palette.primary.main} !important`,
                        color: theme.palette.text.primary,
                        fontWeight: 600,
                        '&:hover': {
                          backgroundColor: `${theme.palette.primary.main}26`,
                        },
                      },
                    },
                  }}
                >
                  {userTags.map((tag) => (
                    <ToggleButton key={tag} value={tag}>
                      {tag}
                    </ToggleButton>
                  ))}
                </ToggleButtonGroup>
              )}
              {libraryLoading && !libraryData ? (
                <Box
                  data-ui="library.grid"
                  sx={{
                    display: 'grid',
                    gap: '16px',
                    gridTemplateColumns: {
                      xs: 'repeat(2, minmax(0, 1fr))',
                      sm: 'repeat(3, minmax(0, 1fr))',
                      md: 'repeat(4, minmax(0, 1fr))',
                      lg: 'repeat(5, minmax(0, 1fr))',
                    },
                  }}
                >
                  {Array.from({ length: 6 }).map((_, index) => (
                    <LibrarySkeletonCard key={`library-skeleton-${index}`} />
                  ))}
                </Box>
              ) : libraryError ? (
                <Box
                  sx={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: 2,
                    p: 2,
                    border: `1px dashed ${theme.palette.divider}`,
                    borderRadius: 2,
                  }}
                >
                  <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
                    Failed to load your library.
                  </Typography>
                  <Button size="small" variant="outlined" onClick={() => void refetchLibrary()} sx={{ textTransform: 'none' }}>
                    Retry
                  </Button>
                </Box>
              ) : visibleLibrary.length > 0 ? (
                <Box
                  data-ui="library.grid"
                  sx={{
                    display: 'grid',
                    gap: '16px',
                    gridTemplateColumns: {
                      xs: 'repeat(2, minmax(0, 1fr))',
                      sm: 'repeat(3, minmax(0, 1fr))',
                      md: 'repeat(4, minmax(0, 1fr))',
                      lg: 'repeat(5, minmax(0, 1fr))',
                    },
                  }}
                >
                  {visibleLibrary.map((comic: any) => (
                    <ComicCard
                      key={`${comic.extension_id}:${comic.ext_id}`}
                      comic={comic}
                      onClick={() => handleComicClick(comic)}
                    />
                  ))}
                </Box>
              ) : (
                renderEmpty(`No ${category}s yet`)
              )}
            </Box>
          )}

          {!hasLibraryContent &&
            !latestQuery.isLoading &&
            !trendingQuery.isLoading &&
            !latestQuery.isError &&
            !trendingQuery.isError &&
            (hideLatest || latestItems.length === 0) &&
            (hideTrending || trendingItems.length === 0) &&
            renderEmpty(`No ${CATEGORY_PLURAL[category]} yet`)}
        </Box>
      </Box>
      <SearchModal
        open={searchSeed !== null}
        initialQuery={searchSeed?.query}
        initialKind={searchSeed?.kind}
        onClose={() => setSearchSeed(null)}
      />
    </>
  );
}
