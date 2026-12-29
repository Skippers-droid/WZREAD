import { useCallback, useEffect, useMemo, useRef } from 'react';
import { Box } from '@mui/material';
import type { Theme, ThemeFrame } from '~/components/types/api';
import { themeFrameUrl, packStorageGet, packStorageSet } from '~/components/theme/pack';
import { useThemePack } from '~/components/theme/ThemePack';

const RATE_WINDOW_MS = 1000;
const RATE_MAX_MESSAGES = 20;

const SLOT_DEFAULT_HEIGHT: Record<string, number> = {
  'sidebar.bottom': 96,
  'library.header': 140,
  'comic.details.bottom': 180,
};

interface ThemeSlotProps {
  name: string;
  fullPage?: boolean;
  entry?: string;
}

export function ThemeSlot({ name, fullPage = false, entry }: ThemeSlotProps) {
  const { packTheme } = useThemePack();
  const frames = useMemo(
    () =>
      (packTheme?.frames ?? []).filter(
        (frame) =>
          frame.slot === name && (entry === undefined || frame.entry === entry),
      ),
    [packTheme, name, entry],
  );

  if (!packTheme || frames.length === 0) return null;

  const fixed = name === 'app.background' || name === 'app.overlay';

  return (
    <Box
      data-ui={`theme.slot.${name}`}
      sx={
        fixed
          ? {
              position: 'fixed',
              inset: 0,
              zIndex: name === 'app.background' ? 0 : 2,
              pointerEvents: 'none',
            }
          : {
              width: '100%',
              height: fullPage ? '100%' : SLOT_DEFAULT_HEIGHT[name] ?? 140,
            }
      }
    >
      {frames.map((frame, index) => (
        <ThemeFrameView
          key={`${frame.entry}-${index}`}
          theme={packTheme}
          frame={frame}
          fixed={fixed}
        />
      ))}
    </Box>
  );
}

interface FrameViewProps {
  theme: Theme;
  frame: ThemeFrame;
  fixed: boolean;
}

function ThemeFrameView({ theme, frame, fixed }: FrameViewProps) {
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const windowStartRef = useRef(0);
  const countRef = useRef(0);
  const { navigateTo, readLibrary, packTheme } = useThemePack();

  const handleMessage = useCallback(
    async (event: MessageEvent) => {
      if (event.source !== iframeRef.current?.contentWindow) return;

      const now = Date.now();
      if (now - windowStartRef.current > RATE_WINDOW_MS) {
        windowStartRef.current = now;
        countRef.current = 0;
      }
      countRef.current += 1;
      if (countRef.current > RATE_MAX_MESSAGES) return;

      const data: any = event.data;
      if (
        !data ||
        typeof data !== 'object' ||
        data.wzreadTheme !== true ||
        typeof data.method !== 'string'
      ) {
        return;
      }

      const id = data.id;
      const respond = (payload: Record<string, unknown>) => {
        iframeRef.current?.contentWindow?.postMessage(
          { wzreadTheme: true, id, ...payload },
          '*',
        );
      };

      const permissions = packTheme?.permissions ?? [];
      const hasPermission = (perm: string) => permissions.includes(perm);

      try {
        switch (data.method) {
          case 'theme.get':
            respond({
              result: {
                name: theme.name,
                folder: theme.folder,
                level: theme.level ?? 'basic',
                darkMode: Boolean(theme.dark_mode),
                permissions,
              },
            });
            break;
          case 'library.read': {
            if (!hasPermission('library.read')) {
              respond({ error: 'permission denied' });
              break;
            }
            respond({ result: await readLibrary() });
            break;
          }
          case 'navigation.open': {
            if (!hasPermission('navigation.open')) {
              respond({ error: 'permission denied' });
              break;
            }
            const path = typeof data.params?.path === 'string' ? data.params.path : '';
            if (!/^\/[A-Za-z0-9\-_/]*$/.test(path) || path.includes('..')) {
              respond({ error: 'invalid path' });
              break;
            }
            navigateTo(path);
            respond({ result: true });
            break;
          }
          case 'storage.get': {
            if (!hasPermission('storage')) {
              respond({ error: 'permission denied' });
              break;
            }
            const key = typeof data.params?.key === 'string' ? data.params.key : '';
            respond({ result: packStorageGet(theme.folder, key) });
            break;
          }
          case 'storage.set': {
            if (!hasPermission('storage')) {
              respond({ error: 'permission denied' });
              break;
            }
            const key = typeof data.params?.key === 'string' ? data.params.key : '';
            const value = typeof data.params?.value === 'string' ? data.params.value : '';
            respond({ result: packStorageSet(theme.folder, key, value) });
            break;
          }
          default:
            respond({ error: 'unknown method' });
        }
      } catch (err) {
        respond({ error: (err as Error)?.message || 'failed' });
      }
    },
    [navigateTo, readLibrary, packTheme, theme],
  );

  useEffect(() => {
    window.addEventListener('message', handleMessage);
    return () => window.removeEventListener('message', handleMessage);
  }, [handleMessage]);

  const frameStyle = fixed
    ? {
        width: '100%',
        height: '100%',
        border: 'none',
        display: 'block',
        pointerEvents: 'none' as const,
      }
    : { width: '100%', height: '100%', border: 'none', display: 'block' };

  return (
    <iframe
      ref={iframeRef}
      src={themeFrameUrl(theme, frame)}
      sandbox="allow-scripts"
      title={`WZREAD theme frame ${frame.slot}`}
      data-ui="theme.frame"
      style={frameStyle}
      referrerPolicy="no-referrer"
    />
  );
}