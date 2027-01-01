import {
  Box,
  CircularProgress,
  CssBaseline,
  Container,
  Typography,
  useTheme,
  Snackbar,
  Alert,
} from '@mui/material';
import { DetailsInfo } from '~/components/ui/layout/hero/info/detailsInfo';
import { useDetails } from '~/components/service/hooks';
import { ThemeSlot } from '~/components/ui/theme/ThemeSlot';

export function Details() {
  const theme = useTheme();
  const {
    extensionId,
    id,
    isLoading,
    error,
    mangaData,
    savedComicId,
    existingComic,
    isInLibrary,
    chaptersWithStatus,
    chapterPage,
    setChapterPage,
    chapterSort,
    setChapterSort,
    chapterPerPage,
    chapterTotal,
    hasMoreChapters,
    tags,
    isSaving,
    isTracking,
    handleChapterClick,
    handleOpenTracking,
    activeSource,
    handleAddToLibrary,
    handleRemoveFromLibrary,
    closeSnackbar,
    snackbar,
  } = useDetails();

  if (isLoading && !mangaData) {
    return (
      <Box
        sx={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          minHeight: '100vh',
        }}
      >
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    );
  }

  if (!mangaData || !mangaData.id) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', minHeight: '100vh', flexDirection: 'column', gap: 2, px: 3, textAlign: 'center' }}>
        <Typography variant="h5" color={theme.palette.text.secondary}>
          Manga not found
        </Typography>
        <Typography variant="body2" color={theme.palette.text.secondary} sx={{ maxWidth: 560 }}>
          {(error as Error)?.message ||
            `Extension "${extensionId}" returned no data for "${id}". The title may not exist on the source, it may have been removed, or the extension may be inactive.`}
        </Typography>
      </Box>
    );
  }

  return (
    <Box
      data-ui="page.details"
      sx={{
        display: 'flex',
        position: 'relative',
        '&::before': {
          content: '""',
          position: 'absolute',
          inset: 0,
          backgroundImage: mangaData.cover ? `url(${mangaData.cover})` : 'none',
          backgroundSize: 'cover',
          backgroundPosition: 'center',
          backgroundRepeat: 'no-repeat',
          filter: `blur(24px) saturate(1.2) brightness(${theme.palette.mode === 'dark' ? 0.55 : 0.75})`,
          zIndex: 0,
          pointerEvents: 'none',
        },
      }}
    >
      <CssBaseline />

      <Box
        sx={{
          flexGrow: 1,
          p: { xs: 2, md: 4 },
          position: 'relative',
          zIndex: 1,
        }}
      >
        <Container maxWidth="lg" sx={{ py: 4 }}>
          <DetailsInfo
            title={mangaData.title}
            altTitle={mangaData.alt_title ?? mangaData.altTitle}
            author={mangaData.author}
            status={mangaData.status}
            genres={mangaData.genres}
            description={mangaData.description}
            cover={mangaData.cover}
            chapters={chaptersWithStatus || []}
            firstChapter={mangaData.first_chapter}
            chapterPage={chapterPage}
            chapterPerPage={chapterPerPage}
            chapterTotal={chapterTotal}
            hasMoreChapters={hasMoreChapters}
            onChapterPageChange={setChapterPage}
            sortOrder={chapterSort === 'asc' ? 'oldest' : 'newest'}
            onSortOrderChange={(order) => {
              setChapterSort(order === 'oldest' ? 'asc' : 'desc');
              setChapterPage(1);
            }}
            extensionId={extensionId}
            id={id}
            comicId={savedComicId || existingComic?.id}
            sourceLink={activeSource?.source_link}
            onChapterClick={handleChapterClick}
            tags={tags}
            onAddToLibrary={handleAddToLibrary}
            onRemoveFromLibrary={handleRemoveFromLibrary}
            onOpenTracking={handleOpenTracking}
            onChapterReadToggle={() => {}}
            isSaving={isSaving}
            isInLibrary={isInLibrary}
            isTracking={isTracking}
          />
        </Container>
        <ThemeSlot name="comic.details.bottom" />
      </Box>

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
            bgcolor: theme.palette.background.paper,
            color: theme.palette.text.primary,
            borderRadius: 2,
            '& .MuiAlert-icon': { color: snackbar.severity === 'success' ? theme.palette.success.main : theme.palette.error.main },
          }}
        >
          {snackbar.message}
        </Alert>
      </Snackbar>
    </Box>
  );
}
