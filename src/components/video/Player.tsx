import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import Hls from 'hls.js';
import { VideoPlayer, Video } from '@videojs/react/video';
import { MediaSocket } from './mediaSocket';
import { makeWsLoader } from './wsLoader';
import { PlayerControls } from './skin/Controls';
import './skin/skin.css';

export interface VideoSubtitle {
  resourceId: string;
  label: string;
  language?: string;
}

export interface VideoPlayerProps {
  sessionId: string;
  resourceId: string;
  title?: string;
  subtitles?: VideoSubtitle[];
  progressKey?: string;
  autoPlay?: boolean;
  onPrevEpisode?: () => void;
  onNextEpisode?: () => void;
  onEnded?: () => void;
  onSaveProgress?: (position: number, duration: number) => void;
}

const SKIP_SECONDS = 85;

export function Player({
  sessionId,
  resourceId,
  title,
  subtitles = [],
  progressKey,
  autoPlay = true,
  onPrevEpisode,
  onNextEpisode,
  onEnded,
  onSaveProgress,
}: VideoPlayerProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const socket = useMemo(() => new MediaSocket(), []);
  const hlsRef = useRef<Hls | null>(null);
  const [levels, setLevels] = useState<{ index: number; label: string }[]>([]);
  const [currentLevel, setCurrentLevel] = useState<number>(-1);
  const [error, setError] = useState<string | null>(null);
  const [subtitleUrls, setSubtitleUrls] = useState<Record<number, string>>({});
  const lastSaveRef = useRef(0);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    setError(null);
    const source = `wzmedia://r/${resourceId}`;
    const resumeAt = (() => {
      if (!progressKey) return 0;
      const raw = localStorage.getItem(`video_progress_${progressKey}`);
      return raw ? Number(raw) || 0 : 0;
    })();

    const applyLevels = (hls: Hls) => {
      setLevels(
        hls.levels.map((level, index) => ({
          index,
          label: level.height ? `${level.height}p` : `Level ${index + 1}`,
        })),
      );
      setCurrentLevel(hls.currentLevel);
    };

    if (Hls.isSupported()) {
      const Loader = makeWsLoader(sessionId, socket);
      const hls = new Hls({
        pLoader: Loader as any,
        loader: Loader as any,
        enableWorker: true,
        backBufferLength: 60,
      });
      hlsRef.current = hls;
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        applyLevels(hls);
        if (resumeAt > 0 && resumeAt < (video.duration || Infinity) - 5) {
          video.currentTime = resumeAt;
        }
        if (autoPlay) {
          void video.play().catch(() => undefined);
        }
      });
      hls.on(Hls.Events.LEVEL_SWITCHED, (_event, data) => setCurrentLevel(data.level));
      hls.on(Hls.Events.ERROR, (_event, data) => {
        if (data.fatal) {
          setError(`Playback error: ${data.type}`);
          hls.destroy();
        }
      });
      hls.loadSource(source);
      hls.attachMedia(video);
      return () => {
        hls.destroy();
        hlsRef.current = null;
      };
    }

    video.src = source;
    if (resumeAt > 0) video.currentTime = resumeAt;
    if (autoPlay) void video.play().catch(() => undefined);
    return () => {
      video.removeAttribute('src');
    };
  }, [sessionId, resourceId, socket, progressKey, autoPlay]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    if (video.canPlayType('application/vnd.apple.mpegurl') && hlsRef.current) {
      return;
    }
    if (!hlsRef.current) {
      video.src = `wzmedia://r/${resourceId}`;
    }
  }, [resourceId]);

  useEffect(() => {
    const created: string[] = [];
    let cancelled = false;
    const load = async () => {
      const next: Record<number, string> = {};
      for (let index = 0; index < subtitles.length; index += 1) {
        const track = subtitles[index];
        try {
          const handle = await socket.open(sessionId, track.resourceId);
          const { bytes } = await handle.done;
          if (cancelled) break;
          const blob = new Blob([bytes], { type: 'text/vtt' });
          const url = URL.createObjectURL(blob);
          created.push(url);
          next[index] = url;
        } catch {
          continue;
        }
      }
      if (!cancelled) setSubtitleUrls(next);
    };
    if (subtitles.length > 0) void load();
    return () => {
      cancelled = true;
      for (const url of created) URL.revokeObjectURL(url);
    };
  }, [subtitles, sessionId, socket]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const save = () => {
      if (!progressKey || !Number.isFinite(video.currentTime)) return;
      if (video.currentTime - lastSaveRef.current < 1) return;
      lastSaveRef.current = video.currentTime;
      localStorage.setItem(`video_progress_${progressKey}`, String(video.currentTime));
      onSaveProgress?.(video.currentTime, video.duration || 0);
    };
    const interval = window.setInterval(() => {
      if (!video.paused) save();
    }, 10_000);
    const onPause = () => save();
    video.addEventListener('pause', onPause);
    video.addEventListener('ended', onPause);
    return () => {
      window.clearInterval(interval);
      video.removeEventListener('pause', onPause);
      video.removeEventListener('ended', onPause);
      save();
    };
  }, [progressKey, onSaveProgress]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) return;
      switch (event.key) {
        case ' ':
          event.preventDefault();
          if (video.paused) void video.play();
          else video.pause();
          break;
        case 'ArrowRight':
          event.preventDefault();
          video.currentTime = Math.min(video.duration || Infinity, video.currentTime + 5);
          break;
        case 'ArrowLeft':
          event.preventDefault();
          video.currentTime = Math.max(0, video.currentTime - 5);
          break;
        case 'f':
        case 'F':
          event.preventDefault();
          if (document.fullscreenElement) void document.exitFullscreen();
          else void video.requestFullscreen?.();
          break;
        default:
          break;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  useEffect(() => () => socket.close(), [socket]);

  const changeLevel = useCallback((index: number) => {
    const hls = hlsRef.current;
    if (!hls) return;
    hls.currentLevel = index;
    setCurrentLevel(index);
  }, []);

  const skip = useCallback((delta: number) => {
    const video = videoRef.current;
    if (!video) return;
    video.currentTime = Math.max(0, Math.min(video.duration || Infinity, video.currentTime + delta));
  }, []);

  const videoWithSubtitles = useMemo(() => subtitles, [subtitles]);

  return (
    <div className="wz-video-player">
      <VideoPlayer>
      <div className="wz-video-stage">
        <Video
          ref={videoRef}
          className="wz-video-element"
          playsInline
          onEnded={() => onEnded?.()}
        >
          {videoWithSubtitles.map((track, index) =>
            subtitleUrls[index] ? (
              <track
                key={track.resourceId}
                kind="subtitles"
                label={track.label}
                srcLang={track.language || 'en'}
                src={subtitleUrls[index]}
                default={index === 0}
              />
            ) : null,
          )}
        </Video>
        {title ? <div className="wz-video-title">{title}</div> : null}
        {error ? <div className="wz-video-error">{error}</div> : null}
        <PlayerControls
          videoRef={videoRef}
          levels={levels}
          currentLevel={currentLevel}
          onLevelChange={changeLevel}
          onSkipBack={() => skip(-SKIP_SECONDS)}
          onSkipForward={() => skip(SKIP_SECONDS)}
          onPrevEpisode={onPrevEpisode}
          onNextEpisode={onNextEpisode}
        />
      </div>
      </VideoPlayer>
    </div>
  );
}