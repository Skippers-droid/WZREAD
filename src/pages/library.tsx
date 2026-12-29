import { Box, Typography, CssBaseline, Paper, Button, ToggleButton, ToggleButtonGroup, Skeleton, useTheme } from '@mui/material';
import { useNavigate } from 'react-router-dom';
import { ComicCard, fetchComicsWithTags, fetchLibraryComics, fetchTags, getReadingHistory } from '~/components';
import { useState, useEffect, useMemo } from 'react';
import { useQuery } from '@tanstack/react-query';
import { getCachedFeatured, setCachedFeatured } from '~/components/service/cache/idb';
import { MediaRow } from '~/components/ui/layout/home/MediaRow';
import { ThemeSlot } from '~/components/ui/theme/ThemeSlot';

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

export function Library() {
  const theme = useTheme();
  const navigate = useNavigate();
  const [category, setCategory] = useState<'comic'|'novel'|'anime'>('comic');
  const [selectedTag, setSelectedTag] = useState<string | null>(null);

  const {
    data: comicsData,
    isLoading: comicsLoading,
    isError: comicsError,
    refetch: refetchComics,
  } = useQuery({
    queryKey: ['comicsWithTags'],
    queryFn: () => fetchComicsWithTags(),
    staleTime: 10 * 60 * 1000,
    gcTime: 60 * 60 * 1000,
  });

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
  });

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

  const [featuredCache, setFeaturedCache] = useState<{ latest: any[]; trending: any[] } | null>(null);

  useEffect(() => {
    let active = true;
    void getCachedFeatured().then((cached) => {
      if (active && cached) setFeaturedCache(cached);
    });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (!comicsData?.groups) return;
    const latest = comicsData.groups['Latest'] ?? [];
    const trending = comicsData.groups['Trending'] ?? [];
    if (latest.length === 0 && trending.length === 0) return;
    setFeaturedCache((prev) => {
      if (prev && prev.latest === latest && prev.trending === trending) return prev;
      return { latest, trending };
    });
    void setCachedFeatured({ latest, trending });
  }, [comicsData]);

  const userTags: string[] = tagsData?.map((t: any) => t.name) ?? [];

  const matchesCategory = (item: any) => {
    const kind = String(item.kind ?? '').toLowerCase();
    const type = String(item.type ?? '').toLowerCase();
    if (kind) return kind === category;
    if (category === 'comic') return type === 'comic' || type === 'manga' || type === '' || type === 'manhwa' || type === 'manhua';
    if (category === 'novel') return type === 'novel' || type === 'light-novel';
    return type === category;
  };

  const latestItems: any[] = (comicsData?.groups?.['Latest'] ?? featuredCache?.latest ?? []).filter(matchesCategory);
  const trendingItems: any[] = (comicsData?.groups?.['Trending'] ?? featuredCache?.trending ?? []).filter(matchesCategory);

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
                justifyContent: 'flex-start',
                alignItems: 'center',
                gap: 2,
                mb: 1.5,
              }}
            >
              {(['comic','novel','anime'] as const).map((cat) => (
                <Button
                  key={cat}
                  variant="text"
                  onClick={() => setCategory(cat)}
                  sx={{
                    color: category === cat ? theme.palette.text.primary : theme.palette.text.secondary,
                    bgcolor: 'transparent',
                    fontSize: '1.5rem',
                    fontWeight: category === cat ? 700 : 400,
                    textTransform: 'capitalize',
                    p: 0,
                    minWidth: 0,
                    '&:hover': { bgcolor: 'transparent', color: theme.palette.text.primary },
                  }}
                >
                  {cat.charAt(0).toUpperCase() + cat.slice(1)}s
                </Button>
              ))}
            </Box>

            {userTags.length > 0 && (
              <ToggleButtonGroup
                exclusive
                value={selectedTag}
                onChange={(_e, value) => setSelectedTag(value)}
                sx={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 1,
                  justifyContent: 'flex-start',
                  '& .MuiToggleButtonGroup-grouped': {
                    border: 'none',
                    borderRadius: '16px !important',
                    ml: '0 !important',
                    px: 1.5,
                    py: 0.25,
                    fontSize: '0.875rem',
                    textTransform: 'none',
                    color: theme.palette.text.secondary,
                    backgroundColor: 'transparent',
                    '&:hover': {
                      backgroundColor: 'transparent',
                      color: theme.palette.text.primary,
                    },
                    '&.Mui-selected': {
                      backgroundColor: 'transparent',
                      color: theme.palette.text.primary,
                      fontWeight: 600,
                      '&:hover': { backgroundColor: 'transparent' },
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

          {hasLibraryContent && (
            <Box sx={{ mb: 4, width: '100%', minWidth: 0 }}>
              <Typography
                variant="h6"
                sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1.5, lineHeight: 1.3 }}
              >
                Your library
              </Typography>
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

          <MediaRow
            title="Latest comics"
            items={latestItems}
            loading={comicsLoading}
            error={comicsError}
            onRetry={() => void refetchComics()}
            renderCard={(item) => <ComicCard comic={item} onClick={() => handleComicClick(item)} />}
          />

          <MediaRow
            title="Trending"
            items={trendingItems}
            loading={comicsLoading}
            error={comicsError}
            onRetry={() => void refetchComics()}
            renderCard={(item) => <ComicCard comic={item} onClick={() => handleComicClick(item)} />}
          />

          {!hasLibraryContent && !comicsLoading && !comicsError && latestItems.length === 0 && trendingItems.length === 0 && (
            renderEmpty(`No ${category}s yet`)
          )}
        </Box>
      </Box>
    </>
  );
}