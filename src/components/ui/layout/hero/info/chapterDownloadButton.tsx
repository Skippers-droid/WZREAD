import {
  Box,
  IconButton,
  Tooltip,
  useTheme,
} from '@mui/material';
import {
  downloadChapter,
  deleteChapterDownload,
  useDownloadQueue,
  downloadKeyFor,
} from '~/components';
import DownloadIcon from '@mui/icons-material/Download';
import DownloadDoneSharpIcon from '@mui/icons-material/DownloadDoneSharp';
import { DownloadRing } from './downloadRing';

export function ChapterDownloadButton({
  chapter,
  extensionId,
  id,
  comicId,
  sourceLink,
  comicTitle,
  downloaded = false,
  onDownloaded,
  onError,
  onDeleted,
}: {
  chapter: any;
  extensionId?: string;
  id?: string;
  comicId?: number;
  sourceLink?: string;
  comicTitle: string;
  downloaded?: boolean;
  onDownloaded: (result: any) => void;
  onError: (error: any) => void;
  onDeleted?: () => void;
}) {
  const theme = useTheme();
  const { getItem, startDownload } = useDownloadQueue();

  const chapterNumber = Number(chapter.number || chapter.id || 0);
  const chapterSlug = String(chapter.slug || chapterNumber);
  const chapterTitle =
    chapter.title || chapter.slug || (chapter.id != null ? String(chapter.id) : `Chapter ${chapterNumber}`);
  const input = {
    extension_id: extensionId || '',
    source_link: sourceLink || '',
    id: id || '',
    chapter_number: chapterNumber,
    chapter_slug: chapterSlug,
    chapter_title: chapterTitle,
    comic_title: comicTitle,
    comic_id: comicId ?? 0,
  };
  const key = downloadKeyFor(input as any);
  const queueItem = getItem(key);

  const isDownloading = queueItem?.status === 'downloading';
  const isDone = queueItem?.status === 'done' || downloaded;
  const progress = queueItem?.progress ?? 0;

  const tooltip = isDone
    ? 'Downloaded (click to delete)'
    : isDownloading
      ? `Downloading ${Math.round(progress)}%`
      : 'Download chapter';

  return (
    <Tooltip title={tooltip}>
      <Box
        sx={{
          position: 'relative',
          width: 40,
          height: 40,
          borderRadius: '50%',
          overflow: 'hidden',
          border: `1.5px solid ${
            queueItem?.status === 'error'
              ? theme.palette.error.main
              : theme.palette.divider
          }`,
          bgcolor: 'transparent',
        }}
      >
        <IconButton
          size="small"
          aria-label={tooltip}
          disabled={isDownloading}
          onClick={(e) => {
            e.stopPropagation();
            if (isDownloading) return;
            if (isDone) {
              if (window.confirm(`Delete "${chapterTitle}"? This cannot be undone.`)) {
                void deleteChapterDownload(input as any)
                  .then(() => onDeleted?.())
                  .catch((error) => onError(error));
              }
              return;
            }
            void startDownload(input as any, () => downloadChapter(input as any))
              .then((result) => onDownloaded(result))
              .catch((error) => onError(error));
          }}
          sx={{
            width: '100%',
            height: '100%',
            color:
              queueItem?.status === 'error'
                ? theme.palette.error.main
                : isDownloading
                  ? theme.palette.primary.main
                  : theme.palette.text.secondary,
          }}
        >
          {isDone ? (
            <DownloadDoneSharpIcon fontSize="small" />
          ) : (
            <DownloadIcon fontSize="small" />
          )}
        </IconButton>
        {isDownloading && <DownloadRing progress={progress} stroke={theme.palette.primary.main} />}
      </Box>
    </Tooltip>
  );
}
