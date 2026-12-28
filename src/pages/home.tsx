import { Box, Typography, CssBaseline, Paper, Grid, useTheme, useMediaQuery, Button } from '@mui/material';
import { useNavigate } from 'react-router-dom';
import { SkeletonCard, ComicCard, fetchComicsWithTags, fetchAllSettings, fetchTags } from '~/components';
import { useState, useEffect, useRef, useCallback } from 'react';
import { useQuery } from '@tanstack/react-query';

const VISIBLE_CARDS = 7;
const CARD_WIDTH = 180;
const GAP = 16;
const SCROLL_SPEED_MS = 3000;

export function Home() {
  const theme = useTheme();
  const navigate = useNavigate();
  const isDesktop = useMediaQuery(theme.breakpoints.up('md'));
  const [category, setCategory] = useState<'comic'|'novel'|'anime'>('comic');
  const [selectedTag, setSelectedTag] = useState<string | null>(null);
  const latestScrollRef = useRef<HTMLDivElement>(null);
  const trendingScrollRef = useRef<HTMLDivElement>(null);

  const { data: comicsData } = useQuery({
    queryKey: ['comicsWithTags'],
    queryFn: () => fetchComicsWithTags(),
    staleTime: 0,
  });

  const { data: tagsData } = useQuery({
    queryKey: ['tags'],
    queryFn: fetchTags,
    staleTime: 0,
  });

  const { data: libraryData, isLoading: libraryLoading } = useQuery({
    queryKey: ['libraryComics'],
    queryFn: () => fetchComicsWithTags(),
    staleTime: 0,
  });

  const userTags: string[] = tagsData?.map((t: any) => t.name) ?? [];

  const matchesCategory = (item: any) =>
    item.kind ? item.kind === category : category === 'comic' ? item.type === 'manga' : item.type === category;

  const latestItems: any[] = (comicsData?.groups?.['Latest'] ?? []).filter(matchesCategory);
  const trendingItems: any[] = (comicsData?.groups?.['Trending'] ?? []).filter(matchesCategory);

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

  const handleComicClick = (comic: any) => {
    navigate(`/details/${comic.extension_id}/${comic.ext_id}`);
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

  const renderCardScroll = useCallback((
    ref: React.RefObject<HTMLDivElement>,
    items: any[],
    title: string,
    height: number,
    fontSize: string,
  ) => {
    const displayItems = items.length > 0 ? items : Array.from({ length: VISIBLE_CARDS }).map((_, i) => ({ __skeleton: true, index: i }));
    const cardWidth = `${CARD_WIDTH}px`;

    return (
      <Box sx={{ width: '100%', minWidth: 0, maxWidth: '100%', mb: { xs: 2, sm: 4 } }}>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 1 }}>
          <Typography variant="h6" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
            {title}
          </Typography>
        </Box>
        <Box
          sx={{
            width: '100%',
            minWidth: 0,
            maxWidth: '100%',
            overflow: 'hidden',
            borderRadius: 2,
          }}
        >
          <Box
            ref={ref}
            sx={{
              display: 'flex',
              gap: `${GAP}px`,
              overflowX: 'auto',
              scrollSnapType: 'x mandatory',
              scrollBehavior: 'smooth',
              width: '100%',
              minWidth: 0,
              '&::-webkit-scrollbar': { display: 'none' },
              msOverflowStyle: 'none',
              scrollbarWidth: 'none',
            }}
          >
            {displayItems.map((item: any, index: number) => {
              if (item.__skeleton) {
                return (
                  <Box key={`skeleton-${index}`} sx={{ flexShrink: 0, minWidth: 0, width: cardWidth, overflow: 'hidden', scrollSnapAlign: 'start' }}>
                    <SkeletonCard height={height} />
                  </Box>
                );
              }
              return (
                <Box key={`${item.id}-${index}`} sx={{ flexShrink: 0, minWidth: 0, width: cardWidth, overflow: 'hidden', scrollSnapAlign: 'start' }}>
                  <ComicCard comic={item} onClick={() => handleComicClick(item)} height={height} fontSize={fontSize} />
                </Box>
              );
            })}
          </Box>
        </Box>
      </Box>
    );
  }, [handleComicClick]);

  useEffect(() => {
    const loadSettings = async () => {
      try {
        await fetchAllSettings();
      } catch (err) {
        console.error('Failed to load hide settings:', err);
      }
    };
    loadSettings();
  }, []);

  useEffect(() => {
    if (!isDesktop) return;

    const setupAutoScroll = (ref: React.RefObject<HTMLDivElement>) => {
      const el = ref.current;
      if (!el) return;

      let interval: number | null = null;
      let isPaused = false;

      const scrollNext = () => {
        if (isPaused) return;
        const first = el.children[0] as HTMLElement | undefined;
        const cardWidth = first ? first.offsetWidth + GAP : 200;
        const maxScroll = el.scrollWidth - el.clientWidth;
        if (maxScroll <= 0) return;
        const nextScroll = el.scrollLeft + cardWidth;

        if (nextScroll >= maxScroll - 10) {
          el.scrollTo({ left: 0, behavior: 'smooth' });
        } else {
          el.scrollTo({ left: nextScroll, behavior: 'smooth' });
        }
      };

      const onMouseEnter = () => { isPaused = true; };
      const onMouseLeave = () => { isPaused = false; };

      el.addEventListener('mouseenter', onMouseEnter);
      el.addEventListener('mouseleave', onMouseLeave);

      interval = window.setInterval(scrollNext, SCROLL_SPEED_MS);

      return () => {
        if (interval !== null) window.clearInterval(interval);
        el.removeEventListener('mouseenter', onMouseEnter);
        el.removeEventListener('mouseleave', onMouseLeave);
      };
    };

    const cleanups: Array<() => void> = [];
    const c1 = setupAutoScroll(latestScrollRef);
    if (c1) cleanups.push(c1);
    const c2 = setupAutoScroll(trendingScrollRef);
    if (c2) cleanups.push(c2);

    return () => {
      cleanups.forEach(fn => fn());
    };
  }, [isDesktop, comicsData]);

  return (
    <>
      <Box sx={{ display: 'flex', minHeight: '100vh' }}>
        <CssBaseline />
        <Box
          component="main"
          sx={{ flexGrow: 1, minWidth: 0, maxWidth: '100%', p: { xs: 1, sm: 3 } }}
        >
          <Box sx={{ display: 'flex', justifyContent: 'center', gap: 2, mb: 2, mt: { xs: 2.5, sm: 0 }, pt: { xs: 1, sm: 0 } }}>
            {(['comic','novel','anime'] as const).map((cat) => (
              <Button
                key={cat}
                variant="text"
                onClick={() => setCategory(cat)}
                sx={{
                  color: category === cat ? theme.palette.text.primary : theme.palette.text.secondary,
                  bgcolor: 'transparent',
                  fontSize: '1.5rem',
                  textTransform: 'capitalize',
                  '&:hover': { bgcolor: 'transparent' },
                }}
              >
                {cat.charAt(0).toUpperCase() + cat.slice(1)}s
              </Button>
            ))}
          </Box>

          {isDesktop && (
            <>
              <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 1, justifyContent: 'center', mb: 2 }}>
                {userTags.map((tag) => (
                  <Button
                    key={tag}
                    variant={selectedTag === tag ? 'contained' : 'text'}
                    onClick={() => setSelectedTag(selectedTag === tag ? null : tag)}
                    sx={{
                      borderRadius: '16px',
                      padding: '2px 8px',
                      backgroundColor: selectedTag === tag ? '#fff' : 'transparent',
                      color: selectedTag === tag ? theme.palette.text.primary : theme.palette.text.secondary,
                      fontSize: '0.875rem',
                      textTransform: 'none',
                      '&:hover': { backgroundColor: 'transparent' },
                    }}
                  >
                    {tag}
                  </Button>
                ))}
              </Box>
              {comicsData && (hasLibraryContent || libraryLoading) && latestItems.length > 0 ? renderCardScroll(latestScrollRef, latestItems, 'Latest Comics', 200, '0.9rem') : null}
              {comicsData && (hasLibraryContent || libraryLoading) && trendingItems.length > 0 ? renderCardScroll(trendingScrollRef, trendingItems, 'Trendings', 220, '0.85rem') : null}
            </>
          )}

          <Box sx={{ mb: 4, pb: 4 }}>
            {libraryLoading ? (
              <Box
                className="shimmer"
                sx={{
                  width: '100%',
                  height: { xs: 240, sm: 320 },
                  borderRadius: 2,
                  overflow: 'hidden',
                  opacity: 0.7,
                  bgcolor: 'action.hover',
                }}
              >
                <Box
                  sx={{
                    width: '100%',
                    height: '100%',
                    bgcolor: 'action.selected',
                    borderRadius: 2,
                  }}
                />
              </Box>
            ) : hasLibraryContent ? (
              libComics.length > 0 ? (
                <Box sx={{ display: 'flex', justifyContent: 'center', width: '100%', minWidth: 0 }}>
                  <Grid container spacing={2} sx={{ justifyContent: 'center' }}>
                    {libComics.map((comic: any) => (
                      <Grid item xs={6} sm={4} md={3} lg={2} key={comic.id}>
                        <ComicCard comic={comic} onClick={() => handleComicClick(comic)} />
                      </Grid>
                    ))}
                  </Grid>
                </Box>
              ) : (
                renderEmpty(`No ${category}s yet`)
              )
            ) : latestItems.length > 0 || trendingItems.length > 0 ? (
              <>
                {latestItems.length > 0 && renderCardScroll(latestScrollRef, latestItems, 'Latest Comics', 200, '0.9rem')}
                {trendingItems.length > 0 && renderCardScroll(trendingScrollRef, trendingItems, 'Trendings', 220, '0.85rem')}
              </>
            ) : (
              renderEmpty(`No ${category}s yet`)
            )}
          </Box>
        </Box>
      </Box>
    </>
  );
}
