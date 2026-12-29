import { useState, useRef, useCallback, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { novelTranslateEngine } from '../reader/novelTranslator';

export interface TTSState {
  speaking: boolean;
  paused: boolean;
  progress: number;
  currentParagraph: number;
  totalParagraphs: number;
}

export interface TTSOptions {
  provider?: 'browser' | 'api';
  mode?: 'whole' | 'one-by-one';
  apiUrl?: string;
  model?: string;
  apiKey?: string;
  speed?: number;
  tone?: number;
  // No customFields here: extra speech-API fields (tts_custom_fields)
  // are stored in settings and merged into the request by the `speech`
  // command in Rust, never passed through the frontend.
}

export function useTTS(options?: TTSOptions) {
  const [state, setState] = useState<TTSState>({
    speaking: false,
    paused: false,
    progress: 0,
    currentParagraph: 0,
    totalParagraphs: 0,
  });

  const optionsRef = useRef<TTSOptions | undefined>(options);
  optionsRef.current = options;

  const paragraphsRef = useRef<string[]>([]);
  const currentIndexRef = useRef(0);
  const isPausedRef = useRef(false);
  const abortRef = useRef<AbortController | null>(null);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const objectUrlRef = useRef<string | null>(null);
  const sessionRef = useRef(0);
  const utteranceDoneRef = useRef<(() => void) | null>(null);

  const cleanupAudio = useCallback(() => {
    const audio = audioRef.current;
    if (audio) {
      audio.pause();
      audio.dispatchEvent(new Event('ended'));
      audio.onended = null;
      audio.onerror = null;
      audioRef.current = null;
    }
    if (objectUrlRef.current) {
      URL.revokeObjectURL(objectUrlRef.current);
      objectUrlRef.current = null;
    }
  }, []);

  const playAudioSrc = useCallback((src: string) => new Promise<void>((resolve, reject) => {
    const audio = new Audio(src);
    audioRef.current = audio;
    audio.onended = () => resolve();
    audio.onerror = () => reject(new Error(`Failed to play TTS audio (code ${audio.error?.code ?? 'unknown'})`));
    audio.play().catch(reject);
  }), []);

  const fetchAudioSrc = useCallback(async (text: string) => {
    // The `speech` command returns raw MP3 bytes (tauri::ipc::Response),
    // which arrive here as an ArrayBuffer over http://ipc.localhost/speech.
    // The postMessage fallback path can instead deliver a plain number[]
    // ([255, 251, ...]) — normalize every shape to bytes first. Passing a
    // number[] straight to Blob would stringify it to "[255,251,...]" text
    // instead of the MP3 file.
    const result = await invoke<ArrayBuffer | Uint8Array | number[]>('speech', { text });
    const bytes: Uint8Array = Array.isArray(result)
      ? Uint8Array.from(result)
      : result instanceof Uint8Array
        ? result
        : new Uint8Array(result);
    const blob = new Blob([bytes], { type: 'audio/mpeg' });
    return { src: URL.createObjectURL(blob), isObjectUrl: true };
  }, []);

  const speakViaApi = useCallback(async (texts: string[], startIndex: number) => {
    const session = ++sessionRef.current;
    abortRef.current?.abort();
    const opts = optionsRef.current;

    abortRef.current = new AbortController();
    const signal = abortRef.current.signal;
    const filtered = texts.filter(t => t.trim().length > 0);
    paragraphsRef.current = filtered;
    currentIndexRef.current = startIndex;
    isPausedRef.current = false;

    if (filtered.length === 0) return;

    const mode = opts?.mode ?? 'one-by-one';

    setState({
      speaking: true,
      paused: false,
      progress: 0,
      currentParagraph: startIndex,
      totalParagraphs: filtered.length,
    });

    try {
      if (mode === 'whole') {
        const wholeText = filtered.slice(startIndex).join('\n\n');
        const { src, isObjectUrl } = await fetchAudioSrc(wholeText);
        objectUrlRef.current = isObjectUrl ? src : null;
        setState(prev => ({ ...prev, progress: 50 }));
        await playAudioSrc(src);
        if (isObjectUrl) {
          URL.revokeObjectURL(src);
          if (objectUrlRef.current === src) objectUrlRef.current = null;
        }
      } else {
        let pending: Promise<{ src: string; isObjectUrl: boolean }> | null = null;
        for (let i = startIndex; i < filtered.length; i++) {
          if (signal.aborted || session !== sessionRef.current) break;
          currentIndexRef.current = i;
          setState(prev => ({
            ...prev,
            currentParagraph: i,
            progress: (i / filtered.length) * 100,
          }));

          const fetched = pending ?? fetchAudioSrc(filtered[i]);
          pending = i + 1 < filtered.length ? fetchAudioSrc(filtered[i + 1]) : null;
          if (pending) void pending.catch(() => undefined);

          const { src, isObjectUrl } = await fetched;
          objectUrlRef.current = isObjectUrl ? src : null;
          await playAudioSrc(src);

          if (isObjectUrl) {
            URL.revokeObjectURL(src);
            if (objectUrlRef.current === src) objectUrlRef.current = null;
          }
        }
      }
    } catch (e) {
      if (signal.aborted || session !== sessionRef.current) return;
      console.error('TTS API error:', e);
      setState(prev => ({ ...prev, speaking: false, paused: false }));
      throw e;
    }

    if (!signal.aborted && session === sessionRef.current) {
      setState(prev => ({ ...prev, speaking: false, paused: false, progress: 100 }));
    }
  }, [fetchAudioSrc, playAudioSrc]);

  const speakLocally = useCallback(async (texts: string[], startIndex: number) => {
    if (!('speechSynthesis' in window)) {
      throw new Error('Speech synthesis is not supported in this environment');
    }
    const session = ++sessionRef.current;
    abortRef.current?.abort();
    abortRef.current = new AbortController();
    const signal = abortRef.current.signal;

    const filtered = texts.filter(t => t.trim().length > 0);
    paragraphsRef.current = filtered;
    currentIndexRef.current = startIndex;
    isPausedRef.current = false;

    if (filtered.length === 0) return;

    setState({
      speaking: true,
      paused: false,
      progress: 0,
      currentParagraph: startIndex,
      totalParagraphs: filtered.length,
    });

    window.speechSynthesis.cancel();

    try {
      for (let i = startIndex; i < filtered.length; i++) {
        if (signal.aborted || session !== sessionRef.current) break;
        currentIndexRef.current = i;
        setState(prev => ({
          ...prev,
          currentParagraph: i,
          progress: (i / filtered.length) * 100,
        }));

        await new Promise<void>((resolve, reject) => {
          const utterance = new SpeechSynthesisUtterance(filtered[i]);
          const opts = optionsRef.current;
          utterance.rate = Math.min(2, Math.max(0.5, opts?.speed ?? 1));
          utterance.pitch = Math.min(2, Math.max(0.5, 1 + ((Math.floor(opts?.tone ?? 0) % 6) - 2) * 0.15));
          let settled = false;
          const finish = () => {
            if (settled) return;
            settled = true;
            utteranceDoneRef.current = null;
            resolve();
          };
          utteranceDoneRef.current = finish;
          utterance.onend = finish;
          utterance.onerror = (event) => {
            if (event.error === 'interrupted' || event.error === 'canceled') {
              finish();
            } else {
              if (settled) return;
              settled = true;
              utteranceDoneRef.current = null;
              reject(new Error(`Speech synthesis failed: ${event.error}`));
            }
          };
          window.speechSynthesis.speak(utterance);
        });
      }
    } catch (e) {
      if (signal.aborted || session !== sessionRef.current) return;
      console.error('Browser TTS error:', e);
      setState(prev => ({ ...prev, speaking: false, paused: false }));
      throw e;
    }

    if (!signal.aborted && session === sessionRef.current) {
      setState(prev => ({ ...prev, speaking: false, paused: false, progress: 100 }));
    }
  }, []);

  const speak = useCallback(async (texts: string[], startIndex: number = 0): Promise<void> => {
    const opts = optionsRef.current;
    if (opts?.provider === 'api') {
      return speakViaApi(texts, startIndex);
    }
    return speakLocally(texts, startIndex);
  }, [speakViaApi, speakLocally]);

  const pause = useCallback(() => {
    if (audioRef.current) audioRef.current.pause();
    else if ('speechSynthesis' in window) window.speechSynthesis.pause();
    isPausedRef.current = true;
    setState(prev => ({ ...prev, paused: true }));
  }, []);

  const resume = useCallback(() => {
    isPausedRef.current = false;
    if (audioRef.current) void audioRef.current.play().catch(() => {});
    else if ('speechSynthesis' in window) window.speechSynthesis.resume();
    setState(prev => ({ ...prev, paused: false }));
  }, []);

  const stop = useCallback(() => {
    sessionRef.current++;
    abortRef.current?.abort();
    cleanupAudio();
    if ('speechSynthesis' in window) window.speechSynthesis.cancel();
    utteranceDoneRef.current?.();
    utteranceDoneRef.current = null;
    isPausedRef.current = false;
    setState({
      speaking: false,
      paused: false,
      progress: 0,
      currentParagraph: 0,
      totalParagraphs: 0,
    });
  }, [cleanupAudio]);

  const skipNext = useCallback(() => {
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current.dispatchEvent(new Event('ended'));
      return;
    }
    if ('speechSynthesis' in window) window.speechSynthesis.cancel();
    utteranceDoneRef.current?.();
  }, []);

  const skipPrev = useCallback(() => {
    if (currentIndexRef.current > 0) {
      currentIndexRef.current -= 2;
      if (currentIndexRef.current < 0) currentIndexRef.current = 0;
      stop();
    }
  }, [stop]);

  useEffect(() => {
    return () => {
      sessionRef.current++;
      abortRef.current?.abort();
      cleanupAudio();
      if ('speechSynthesis' in window) window.speechSynthesis.cancel();
    };
  }, [cleanupAudio]);

  return {
    state,
    speak,
    pause,
    resume,
    stop,
    skipNext,
    skipPrev,
    setProgress: (progress: number) => setState(prev => ({ ...prev, progress })),
  };
}

export function useNovelTTS(paragraphs: string[], isNovel: boolean, options?: TTSOptions) {
  const tts = useTTS(options);

  const startReading = useCallback(async (startIndex: number = 0): Promise<void> => {
    if (!isNovel || paragraphs.length === 0) return;
    return tts.speak(paragraphs, startIndex);
  }, [tts, paragraphs, isNovel]);

  const stopReading = useCallback(() => {
    tts.stop();
  }, [tts]);

  const pauseReading = useCallback(() => {
    tts.pause();
  }, [tts]);

  const resumeReading = useCallback(() => {
    tts.resume();
  }, [tts]);

  useEffect(() => {
    if (!isNovel) return;
    if (!tts.state.speaking && !tts.state.paused) return;
    novelTranslateEngine.setAnchor(tts.state.currentParagraph + 1);
  }, [isNovel, tts.state.speaking, tts.state.paused, tts.state.currentParagraph]);

  return {
    ...tts,
    startReading,
    stopReading,
    pauseReading,
    resumeReading,
  };
}
