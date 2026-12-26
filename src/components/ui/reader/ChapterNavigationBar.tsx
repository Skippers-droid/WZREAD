import { Box, Button } from '@mui/material';

interface ChapterNavigationBarProps {
  isAnimeBook: boolean;
  currentChapterNum: number;
  minChapterNum: number;
  handlePrevChapter: () => void;
  handleNextChapter: () => void;
}

export function ChapterNavigationBar({
  isAnimeBook,
  currentChapterNum,
  minChapterNum,
  handlePrevChapter,
  handleNextChapter,
}: ChapterNavigationBarProps) {
  return (
    <Box
      sx={{
        display: 'flex',
        justifyContent: 'space-between',
        gap: 2,
        maxWidth: '900px',
        mx: 'auto',
        width: '100%',
        mt: 4,
        mb: 2,
      }}
    >
      <Button
        variant="outlined"
        disabled={currentChapterNum - 1 < minChapterNum}
        onClick={handlePrevChapter}
      >
        Previous {isAnimeBook ? 'Episode' : 'Chapter'}
      </Button>
      <Button variant="contained" onClick={handleNextChapter}>
        Next {isAnimeBook ? 'Episode' : 'Chapter'}
      </Button>
    </Box>
  );
}
