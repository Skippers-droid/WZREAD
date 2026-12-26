import { useQuery } from '@tanstack/react-query';
import { useChapterData, useNovelChapter } from '~/components';

interface UseChapterLoadingParams {
  extensionId: string;
  id: string;
  chapterNumber: string;
}

export function useChapterLoading({
  extensionId,
  id,
  chapterNumber,
}: UseChapterLoadingParams) {
  const chapterSlug = `${chapterNumber}`;

  const { data: chapterBundle } = useQuery({
    queryKey: ['chapterBundle', extensionId, id],
    queryFn: async () => {
      const { fetchChapterBundle } = await import('~/components');
      return fetchChapterBundle(extensionId, id);
    },
    enabled: !!extensionId && !!id,
    staleTime: 5 * 60 * 1000,
  });

  const comicData = chapterBundle?.comic ?? null;
  const sources = chapterBundle?.sources;
  const activeSource = sources?.find((s: any) => s.is_active == 1);

  const sourceExtensions = chapterBundle?.sourceExtensions;
  const extensionKind = String(
    (sourceExtensions?.extensions?.find(
      (ext: any) => ext.id?.toLowerCase() === extensionId?.toLowerCase(),
    ) as any)?.kind ?? '',
  ).toLowerCase();

  const comicType = String(
    (comicData as any)?.type_ ?? (comicData as any)?.type ?? '',
  ).toLowerCase();

  const isNovelBook =
    extensionKind === 'novel' ||
    (extensionKind !== 'anime' && extensionKind !== 'comic' && comicType === 'novel') ||
    (extensionKind === '' && id.startsWith('novel__'));

  const isAnimeBookByMeta =
    extensionKind === 'anime' ||
    (extensionKind === '' &&
      (id.startsWith('anime__') || comicType === 'anime'));

  const {
    images,
    totalImages,
    isLoading: imagesLoading,
    isLoadingMore,
    error: imagesError,
    mediaType,
    videoSource,
    streams,
    setVideoSource,
    errorReason: dataErrorReason,
    cloudflareChallengeUrl,
  } = useChapterData({
    extensionId,
    id,
    chapterNumber,
    chapterSlug,
    chapterTitle: `Chapter ${chapterNumber}`,
    comicTitle: comicData?.title || 'Unknown Comic',
    comicId: comicData?.id || 0,
    sourceLink: activeSource?.source_link || '',
    enabled: !isNovelBook,
  });

  const isAnimeBook =
    isAnimeBookByMeta || mediaType === 'video' || !!videoSource || streams.length > 0;

  const { data: mangaInfoData } = useQuery({
    queryKey: ['mangaInfo', extensionId, id],
    queryFn: async () => {
      const { fetchComicDetails } = await import('~/components');
      return fetchComicDetails(extensionId, id, true);
    },
    enabled: !!extensionId && !!id && isAnimeBook,
    staleTime: 5 * 60 * 1000,
  });

  const episodeList: Array<{ number: number; slug: string; title: string }> =
    mangaInfoData?.manga?.chapters ?? [];

  const {
    novelChapter,
    paragraphs: novelParagraphs,
    isLocked: novelIsLocked,
    isLoading: novelLoading,
    error: novelError,
  } = useNovelChapter({
    extensionId,
    id,
    chapterSlug,
    enabled: isNovelBook,
  });

  const comicId = comicData?.id || 0;

  return {
    chapterBundle,
    comicData,
    comicId,
    sources,
    activeSource,
    sourceExtensions,
    extensionKind,
    comicType,
    isNovelBook,
    isAnimeBook,
    isAnimeBookByMeta,
    chapterSlug,
    images,
    totalImages,
    imagesLoading,
    isLoadingMore,
    imagesError,
    mediaType,
    videoSource,
    streams,
    setVideoSource,
    dataErrorReason,
    cloudflareChallengeUrl,
    episodeList,
    novelChapter,
    novelParagraphs,
    novelIsLocked,
    novelLoading,
    novelError,
    contentCount: isNovelBook ? novelParagraphs.length : images.length,
  };
}
