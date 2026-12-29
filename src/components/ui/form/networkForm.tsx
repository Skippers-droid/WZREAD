import { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Button,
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

  const refresh = useCallback(async () => {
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
    void refresh();
  }, [refresh]);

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

  return (
    <Paper
      elevation={0}
      sx={{
        p: 3,
        mb: 3,
        bgcolor: theme.palette.glass.main,
        backdropFilter: 'blur(18px) saturate(140%)',
        borderRadius: 2,
        border: `1px solid ${theme.palette.divider}`,
      }}
    >
      <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1 }}>
        Network access
      </Typography>
      <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 2 }}>
        Let other devices on your home network open WZREAD in a browser and connect to this library.
      </Typography>

      <Alert severity="warning" sx={{ mb: 2 }}>
        HTTP is not encrypted. Use this only on a trusted home network. Do not forward this port to the internet.
      </Alert>

      <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 2, mb: 1, flexWrap: 'wrap' }}>
        <Box sx={{ minWidth: 0 }}>
          <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
            Allow access from my network
          </Typography>
          <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
            {status?.enabled && status?.running_port
              ? `Listening at ${status.url}`
              : 'Off. The server only accepts loopback connections.'}
          </Typography>
        </Box>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <TextField
            label="Port"
            type="number"
            size="small"
            value={port}
            onChange={(event) => setPort(event.target.value)}
            inputProps={{ min: 1, max: 65535 }}
            sx={{ width: 100 }}
            disabled={status?.enabled}
          />
          <Switch
            checked={Boolean(status?.enabled)}
            disabled={busy}
            onChange={(_event, checked) => void setAccess(checked)}
            sx={{ color: status?.enabled ? theme.palette.primary.main : theme.palette.text.secondary }}
          />
        </Box>
      </Box>

      {status?.enabled && status?.url && (
        <Box sx={{ mt: 1 }}>
          <Typography variant="body2" sx={{ color: theme.palette.text.secondary, wordBreak: 'break-all' }}>
            Open this address in a browser on your network: {status.url}
          </Typography>
        </Box>
      )}

      {error && (
        <Alert severity="error" sx={{ mt: 2 }}>
          {error}
        </Alert>
      )}

      {status?.enabled && (
        <Button variant="text" size="small" onClick={() => void refresh()} disabled={busy} sx={{ mt: 1 }}>
          Refresh
        </Button>
      )}
    </Paper>
  );
}