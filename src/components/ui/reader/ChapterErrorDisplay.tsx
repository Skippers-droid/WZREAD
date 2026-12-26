import { Box, Typography } from '@mui/material';
import LockIcon from '@mui/icons-material/Lock';

interface ChapterErrorDisplayProps {
  isLoading: boolean;
  challengeVisible: boolean;
  challengeUrl: string | null;
  chapterError: any;
  isNovelBook: boolean;
  novelChapter: any;
  novelIsLocked: boolean;
  novelParagraphs: any[];
  novelError: any;
  isAnimeBook: boolean;
  videoSource: string | null;
  streams: any[];
  images: string[];
  extensionId: string;
  id: string;
  chapterNumber: string;
  dataErrorReason: string;
  imagesError: any;
}

export function ChapterErrorDisplay({
  isLoading,
  challengeVisible,
  challengeUrl,
  chapterError,
  isNovelBook,
  novelChapter,
  novelIsLocked,
  novelParagraphs,
  novelError,
  isAnimeBook,
  videoSource,
  streams,
  images,
  extensionId,
  id,
  chapterNumber,
  dataErrorReason,
  imagesError,
}: ChapterErrorDisplayProps) {
  if (isLoading) {
    return (
      <Box
        sx={{
          display: 'flex',
          height: '100vh',
          justifyContent: 'center',
          alignItems: 'center',
          bgcolor: 'background.default',
        }}
      >
        <Box
          sx={{
            color: 'primary.main',
          }}
          role="status"
          aria-label="Loading"
        />
      </Box>
    );
  }

  if (challengeVisible && challengeUrl) {
    return null; // Handled by ChapterCloudflareChallenge
  }

  if (chapterError) {
    return (
      <Box
        sx={{
          display: 'flex',
          height: '100vh',
          justifyContent: 'center',
          alignItems: 'center',
          bgcolor: 'background.default',
          flexDirection: 'column',
          gap: 2,
        }}
      >
        <Typography variant="h5" color="text.secondary">
          Error loading chapter
        </Typography>
        <Typography variant="body2" color="text.disabled">
          {isNovelBook
            ? 'Failed to load chapter text. Please try again later.'
            : 'Failed to load chapter images. Please try again later.'}
        </Typography>
        <Typography
          variant="body2"
          color="text.secondary"
          sx={{ maxWidth: 560, textAlign: 'center' }}
        >
          {chapterError.message ||
            dataErrorReason ||
            `Extension "${extensionId}" returned an error for chapter ${chapterNumber} of "${id}".`}
        </Typography>
      </Box>
    );
  }

  if (isNovelBook && novelIsLocked) {
    return (
      <Box
        sx={{
          display: 'flex',
          height: '100vh',
          justifyContent: 'center',
          alignItems: 'center',
          bgcolor: 'background.default',
          flexDirection: 'column',
          gap: 2,
          px: 3,
          textAlign: 'center',
        }}
      >
        <LockIcon sx={{ fontSize: 48, color: 'text.secondary' }} />
        <Typography
          variant="h5"
          sx={{ color: 'text.primary', fontWeight: 'bold' }}
        >
          {novelChapter?.title || `Chapter ${chapterNumber}`}
        </Typography>
        <Typography variant="body2" color="text.disabled">
          This chapter is locked and its text is not available.
        </Typography>
        <Typography
          variant="body2"
          color="text.secondary"
          sx={{ maxWidth: 560, textAlign: 'center' }}
        >
          {novelError?.message ||
            `Extension "${extensionId}" marked chapter ${chapterNumber} of "${id}" as locked.`}
        </Typography>
      </Box>
    );
  }

  if (isNovelBook && novelParagraphs.length === 0) {
    return (
      <Box
        sx={{
          display: 'flex',
          height: '100vh',
          justifyContent: 'center',
          alignItems: 'center',
          bgcolor: 'background.default',
          flexDirection: 'column',
          gap: 2,
        }}
      >
        <Typography variant="h5" color="text.secondary">
          No text found for this chapter
        </Typography>
        <Typography variant="body2" color="text.disabled">
          No text was returned for this chapter. Please try a different chapter.
        </Typography>
        <Typography
          variant="body2"
          color="text.secondary"
          sx={{ maxWidth: 560, textAlign: 'center' }}
        >
          {novelError?.message ||
            `Extension "${extensionId}" returned no text for chapter ${chapterNumber} of "${id}". The chapter may not exist on the source, or the extension may be inactive.`}
        </Typography>
      </Box>
    );
  }

  if (isAnimeBook && !videoSource && streams.length === 0) {
    return (
      <Box
        sx={{
          display: 'flex',
          height: '100vh',
          justifyContent: 'center',
          alignItems: 'center',
          bgcolor: 'background.default',
          flexDirection: 'column',
          gap: 2,
        }}
      >
        <Typography variant="h5" color="text.secondary">
          No video streams found for this episode
        </Typography>
        <Typography variant="body2" color="text.disabled">
          No streams were returned for this episode. Please try a different episode.
        </Typography>
        <Typography
          variant="body2"
          color="text.secondary"
          sx={{ maxWidth: 560, textAlign: 'center' }}
        >
          {imagesError?.message ||
            dataErrorReason ||
            `Extension "${extensionId}" returned 0 streams for episode ${chapterNumber} of "${id}". The episode may not exist on the source, or the extension may be inactive.`}
        </Typography>
      </Box>
    );
  }

  if (!isNovelBook && images.length === 0 && !isAnimeBook) {
    return (
      <Box
        sx={{
          display: 'flex',
          height: '100vh',
          justifyContent: 'center',
          alignItems: 'center',
          bgcolor: 'background.default',
          flexDirection: 'column',
          gap: 2,
        }}
      >
        <Typography variant="h5" color="text.secondary">
          No images found for this chapter
        </Typography>
        <Typography variant="body2" color="text.disabled">
          No images were found for this chapter. Please try a different chapter.
        </Typography>
        <Typography
          variant="body2"
          color="text.secondary"
          sx={{ maxWidth: 560, textAlign: 'center' }}
        >
          {imagesError?.message ||
            dataErrorReason ||
            `Extension "${extensionId}" returned no images for chapter ${chapterNumber} of "${id}". The chapter may not exist on the source, or the extension may be inactive.`}
        </Typography>
      </Box>
    );
  }

  return null;
}
