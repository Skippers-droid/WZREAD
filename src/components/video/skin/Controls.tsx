import { useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';

export interface PlayerControlsProps {
  videoRef: RefObject<HTMLVideoElement | null>;
  levels: { index: number; label: string }[];
  currentLevel: number;
  onLevelChange: (index: number) => void;
  onSkipBack: () => void;
  onSkipForward: () => void;
  onPrevEpisode?: () => void;
  onNextEpisode?: () => void;
}

export function PlayerControls({
  videoRef,
  levels,
  currentLevel,
  onLevelChange,
  onSkipBack,
  onSkipForward,
  onPrevEpisode,
  onNextEpisode,
}: PlayerControlsProps) {
  const [paused, setPaused] = useState(true);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [volume, setVolume] = useState(1);
  const [speed, setSpeed] = useState(1);
  const [fullscreen, setFullscreen] = useState(false);
  const barRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const onPlay = () => setPaused(false);
    const onPause = () => setPaused(true);
    const onTime = () => setCurrentTime(video.currentTime);
    const onDuration = () => setDuration(Number.isFinite(video.duration) ? video.duration : 0);
    const onVolume = () => setVolume(video.volume);
    video.addEventListener('play', onPlay);
    video.addEventListener('pause', onPause);
    video.addEventListener('timeupdate', onTime);
    video.addEventListener('loadedmetadata', onDuration);
    video.addEventListener('durationchange', onDuration);
    video.addEventListener('volumechange', onVolume);
    return () => {
      video.removeEventListener('play', onPlay);
      video.removeEventListener('pause', onPause);
      video.removeEventListener('timeupdate', onTime);
      video.removeEventListener('loadedmetadata', onDuration);
      video.removeEventListener('durationchange', onDuration);
      video.removeEventListener('volumechange', onVolume);
    };
  }, [videoRef]);

  useEffect(() => {
    const onFullscreen = () => setFullscreen(Boolean(document.fullscreenElement));
    document.addEventListener('fullscreenchange', onFullscreen);
    return () => document.removeEventListener('fullscreenchange', onFullscreen);
  }, []);

  const togglePlay = () => {
    const video = videoRef.current;
    if (!video) return;
    if (video.paused) void video.play();
    else video.pause();
  };

  const seekTo = (clientX: number) => {
    const video = videoRef.current;
    const bar = barRef.current;
    if (!video || !bar || duration <= 0) return;
    const rect = bar.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    video.currentTime = ratio * duration;
  };

  const toggleFullscreen = () => {
    const video = videoRef.current;
    if (!video) return;
    if (document.fullscreenElement) void document.exitFullscreen();
    else void video.requestFullscreen?.();
  };

  const progress = duration > 0 ? (currentTime / duration) * 100 : 0;

  return (
    <div className="wz-video-controls">
      <div
        className="wz-video-progress"
        ref={barRef}
        onClick={(event) => seekTo(event.clientX)}
        role="slider"
        aria-valuemin={0}
        aria-valuemax={duration}
        aria-valuenow={currentTime}
      >
        <div className="wz-video-progress-fill" style={{ width: `${progress}%` }} />
      </div>
      <div className="wz-video-buttons">
        {onPrevEpisode ? (
          <button type="button" onClick={onPrevEpisode} aria-label="Previous episode">
            Prev
          </button>
        ) : null}
        <button type="button" onClick={onSkipBack} aria-label="Skip back 85 seconds">
          -85s
        </button>
        <button type="button" onClick={togglePlay} aria-label={paused ? 'Play' : 'Pause'}>
          {paused ? 'Play' : 'Pause'}
        </button>
        <button type="button" onClick={onSkipForward} aria-label="Skip forward 85 seconds">
          +85s
        </button>
        {onNextEpisode ? (
          <button type="button" onClick={onNextEpisode} aria-label="Next episode">
            Next
          </button>
        ) : null}
        <span className="wz-video-time">
          {formatTime(currentTime)} / {formatTime(duration)}
        </span>
        {levels.length > 1 ? (
          <select
            aria-label="Quality"
            value={currentLevel}
            onChange={(event) => {
              const value = Number(event.target.value);
              onLevelChange(value);
            }}
          >
            <option value={-1}>Auto</option>
            {levels.map((level) => (
              <option key={level.index} value={level.index}>
                {level.label}
              </option>
            ))}
          </select>
        ) : null}
        <select
          aria-label="Speed"
          value={speed}
          onChange={(event) => {
            const value = Number(event.target.value);
            setSpeed(value);
            if (videoRef.current) videoRef.current.playbackRate = value;
          }}
        >
          {[0.5, 0.75, 1, 1.25, 1.5, 2].map((rate) => (
            <option key={rate} value={rate}>
              {rate}x
            </option>
          ))}
        </select>
        <input
          aria-label="Volume"
          type="range"
          min={0}
          max={1}
          step={0.05}
          value={volume}
          onChange={(event) => {
            const value = Number(event.target.value);
            setVolume(value);
            if (videoRef.current) videoRef.current.volume = value;
          }}
        />
        <button type="button" onClick={toggleFullscreen} aria-label="Fullscreen">
          {fullscreen ? 'Exit' : 'Fullscreen'}
        </button>
      </div>
    </div>
  );
}

function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '0:00';
  const total = Math.floor(seconds);
  const minutes = Math.floor(total / 60);
  const secs = total % 60;
  return `${minutes}:${secs.toString().padStart(2, '0')}`;
}