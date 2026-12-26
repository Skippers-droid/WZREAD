import { useEffect, useRef, useCallback } from 'react';
import { setSetting } from '~/components';

interface UseChapterAnimeParams {
  isAnimeBook: boolean;
  autoPlay: boolean;
  autoNext: boolean;
  extensionId: string;
  id: string;
  chapterNumber: string;
  videoSource: string | null;
  onNextChapter: () => void;
}

export function useChapterAnime({
  isAnimeBook,
  autoPlay,
  autoNext,
  extensionId,
  id,
  chapterNumber,
  videoSource,
  onNextChapter,
}: UseChapterAnimeParams) {
  const animePosKey = `anime_position_${extensionId}_${id}_${chapterNumber}`;
  const animePosLocalKey = `animePos:${extensionId}:${id}:${chapterNumber}`;
  const lastSavedPosRef = useRef(0);

  const saveAnimePosition = useCallback(
    (video: HTMLVideoElement | null, force = false) => {
      if (!video || !Number.isFinite(video.currentTime) || video.currentTime < 5)
        return;
      if (video.ended) return;
      if (!force && Math.abs(video.currentTime - lastSavedPosRef.current) < 5)
        return;
      lastSavedPosRef.current = video.currentTime;
      const rounded = Math.round(video.currentTime);
      try {
        localStorage.setItem(animePosLocalKey, String(video.currentTime));
      } catch {}
      void setSetting(animePosKey, rounded).catch(() => {});
    },
    [animePosKey, animePosLocalKey, setSetting],
  );

  const clearAnimePosition = useCallback(() => {
    lastSavedPosRef.current = 0;
    try {
      localStorage.removeItem(animePosLocalKey);
    } catch {}
    void setSetting(animePosKey, 0).catch(() => {});
  }, [animePosKey, animePosLocalKey, setSetting]);

  useEffect(() => {
    if (!isAnimeBook || !autoPlay) return;
    const video = document.getElementById('anime-video-player') as HTMLVideoElement | null;
    if (video && typeof video.play === 'function' && video.paused) {
      void video.play().catch(() => {});
    }
  }, [isAnimeBook, autoPlay, videoSource]);

  useEffect(() => {
    if (!isAnimeBook) return;
    const video = document.getElementById('anime-video-player') as HTMLVideoElement | null;
    if (!video) return;
    video.onended = () => {
      clearAnimePosition();
      if (autoNext) onNextChapter();
    };
    return () => {
      video.onended = null;
    };
  }, [isAnimeBook, autoNext, videoSource, clearAnimePosition, onNextChapter]);

  useEffect(() => {
    const onBeforeUnload = () => {
      const video = document.getElementById('anime-video-player') as HTMLVideoElement | null;
      saveAnimePosition(video, true);
    };
    window.addEventListener('beforeunload', onBeforeUnload);
    return () => {
      window.removeEventListener('beforeunload', onBeforeUnload);
      const video = document.getElementById('anime-video-player') as HTMLVideoElement | null;
      if (video && !video.ended) saveAnimePosition(video, true);
    };
  }, [isAnimeBook, videoSource, saveAnimePosition]);

  return {
    saveAnimePosition,
    clearAnimePosition,
  };
}
