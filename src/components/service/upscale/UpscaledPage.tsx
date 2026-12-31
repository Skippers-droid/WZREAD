import { useEffect, useRef, useState } from 'react';
import { Box } from '@mui/material';
import {
  enqueueUpscale,
  enqueueUpscaleBitmap,
  getCachedUpscale,
  dropCachedUpscale,
  type ResolvedUpscaleMode,
  type UpscaleOutcome,
} from '~/components/service/upscale/upscaleQueue';

type UpscaleModeSetting = 'off' | 'auto' | 'webgpu' | 'cpu';

let adapterSupport: Promise<boolean> | null = null;

function webgpuSupported(): Promise<boolean> {
  if (!adapterSupport) {
    adapterSupport = (async () => {
      try {
        if (!navigator.gpu) return false;
        const adapter = await navigator.gpu.requestAdapter();
        return Boolean(adapter);
      } catch {
        return false;
      }
    })();
  }
  return adapterSupport;
}

interface UpscaledPageProps {
  pageId: string;
  url: string;
  mode: UpscaleModeSetting;
  naturalWidth: number;
  displayedWidth: number;
  pixelRatio: number;
}

export function UpscaledPage({
  pageId,
  url,
  mode,
  naturalWidth,
  displayedWidth,
  pixelRatio,
}: UpscaledPageProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [ready, setReady] = useState(false);
  const [resolved, setResolved] = useState<ResolvedUpscaleMode>('off');
  const [outcome, setOutcome] = useState<UpscaleOutcome | null>(() => getCachedUpscale(pageId) ?? null);

  useEffect(() => {
    if (mode === 'off') {
      setResolved('off');
      return;
    }
    if (mode === 'auto') {
      let active = true;
      void webgpuSupported().then((supported) => {
        if (active) setResolved(supported ? 'webgpu' : 'cpu');
      });
      return () => {
        active = false;
      };
    }
    setResolved(mode);
  }, [mode]);

  useEffect(() => {
    if (resolved === 'off') return;
    if (naturalWidth >= displayedWidth * pixelRatio) return;
    const cached = getCachedUpscale(pageId);
    if (cached) {
      setOutcome(cached);
      setReady(true);
      return;
    }
    if (url.startsWith('data:')) {
      setOutcome(null);
      setReady(false);
      fetch(url)
        .then((response) => response.blob())
        .then((blob) => createImageBitmap(blob))
        .then((bitmap) => {
          enqueueUpscaleBitmap(pageId, bitmap, resolved);
        })
        .catch(() => undefined);
    } else {
      setOutcome(null);
      setReady(false);
      enqueueUpscale(pageId, url, resolved);
    }
  }, [pageId, url, resolved, naturalWidth, displayedWidth, pixelRatio]);

  useEffect(() => {
    if (!outcome) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    canvas.width = outcome.width;
    canvas.height = outcome.height;
    const context = canvas.getContext('2d');
    if (!context) return;
    context.drawImage(outcome.canvas, 0, 0);
    setReady(true);
    return () => {
      if (outcome) dropCachedUpscale(pageId);
    };
  }, [outcome, pageId]);

  if (resolved === 'off' || !ready || !outcome) return null;
  return (
    <Box
      sx={{
        position: 'absolute',
        inset: 0,
        pointerEvents: 'none',
        opacity: 1,
        transition: 'opacity 220ms ease',
      }}
    >
      <canvas
        ref={canvasRef}
        style={{
          width: '100%',
          height: '100%',
          objectFit: 'fill',
          display: 'block',
        }}
      />
    </Box>
  );
}
