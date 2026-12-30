import { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Paper,
  Switch,
  TextField,
  Typography,
  useTheme,
} from '@mui/material';
import { invoke } from '@tauri-apps/api/core';
import { isTauriRuntime } from '~/api/runtime';

interface WebStatus {
  enabled: boolean;
  configured_port: number;
  running_port: number | null;
  url: string;
  ip: string;
}

export function NetworkForm() {
  const theme = useTheme();
  const [status, setStatus] = useState<WebStatus | null>(null);
  const [port, setPort] = useState('8787');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isHost = isTauriRuntime();

  const loadStatus = useCallback(async () => {
    if (!isHost) return;
    try {
      const result = await invoke<WebStatus>('web_status');
      setStatus(result);
      if (result?.configured_port) setPort(String(result.configured_port));
    } catch (err) {
      setError((err as Error)?.message || 'Could not read network status');
    }
  }, [isHost]);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  if (!isHost) return null;

  const setAccess = async (enabled: boolean) => {
    setBusy(true);
    setError(null);
    try {
      const numericPort = Number(port);
      const result = await invoke<WebStatus>('web_set_access', {
        enabled,
        port: Number.isFinite(numericPort) && numericPort > 0 ? Math.floor(numericPort) : 8787,
      });
      setStatus(result);
    } catch (err) {
      setError((err as Error)?.message || 'Failed to change network access');
    } finally {
      setBusy(false);
    }
  };

  const enabled = Boolean(status?.enabled);

  return (
    <Paper
      elevation={0}
      sx={{
        p: { xs: 2.5, sm: 3 },
        mb: 3,
        bgcolor: theme.palette.glass.main,
        backdropFilter: 'blur(18px) saturate(140%)',
        borderRadius: 2,
        border: `1px solid ${theme.palette.divider}`,
      }}
    >
      <Box sx={{ mb: 2.5 }}>
        <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 0.75 }}>
          Network access
        </Typography>
        <Typography variant="body2" sx={{ color: theme.palette.text.secondary, lineHeight: 1.6 }}>
          Let other devices on your home network open WZREAD in a browser and connect to this library.
        </Typography>
      </Box>

      <Box
        sx={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 2,
          flexWrap: 'wrap',
          p: 2,
          mb: enabled ? 2 : 0,
          borderRadius: 1.5,
          border: `1px solid ${enabled ? `${theme.palette.success.main}88` : theme.palette.divider}`,
          bgcolor: 'transparent',
        }}
      >
        <Box sx={{ minWidth: 0, flex: '1 1 240px' }}>
          <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600, mb: 0.5 }}>
            Allow access from my network
          </Typography>
          <Typography variant="caption" sx={{ color: theme.palette.text.secondary, display: 'block', lineHeight: 1.5 }}>
            {enabled && status?.running_port
              ? `Listening at ${status.url}`
              : 'Off. Other devices cannot connect.'}
          </Typography>
        </Box>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5, flexShrink: 0 }}>
          <TextField
            label="Port"
            type="number"
            size="small"
            value={port}
            onChange={(event) => setPort(event.target.value)}
            inputProps={{ min: 1, max: 65535 }}
            sx={{ width: 112 }}
            disabled={enabled || busy}
          />
          <Switch
            checked={enabled}
            disabled={busy}
            onChange={(_event, checked) => void setAccess(checked)}
            sx={{ color: enabled ? theme.palette.success.main : theme.palette.text.secondary }}
          />
        </Box>
      </Box>

      {enabled && status?.url && (
        <Box
          sx={{
            p: 2,
            borderRadius: 1.5,
            border: `1px solid ${theme.palette.divider}`,
          }}
        >
          <Typography variant="caption" sx={{ color: theme.palette.text.secondary, display: 'block', mb: 0.75 }}>
            Open this address in a browser on your network
          </Typography>
          <Typography
            variant="body2"
            sx={{
              color: theme.palette.text.primary,
              fontFamily: 'monospace',
              overflowWrap: 'anywhere',
              wordBreak: 'break-word',
              lineHeight: 1.6,
            }}
          >
            {status.url}
          </Typography>
        </Box>
      )}

      {error && (
        <Alert severity="error" sx={{ mt: 2 }}>
          {error}
        </Alert>
      )}
    </Paper>
  );
}
