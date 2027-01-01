import { useState, useEffect, useCallback } from 'react';
import { Snackbar, Alert, Slide } from '@mui/material';
import type { SlideProps } from '@mui/material/Slide';
import { useExtensionInstallingEvent } from '~/components/service/hooks/events/useAppEvents';

function SlideUp(props: SlideProps) {
  return <Slide {...props} direction="up" />;
}

interface InstallingNotification {
  extension_id: string;
  extension_name: string;
  is_update: boolean;
}

export function ExtensionInstallingToast() {
  const [notification, setNotification] = useState<InstallingNotification | null>(null);
  const [open, setOpen] = useState(false);

  const handleEvent = useCallback((payload: InstallingNotification) => {
    setNotification(payload);
    setOpen(true);
  }, []);

  useExtensionInstallingEvent(handleEvent);

  const handleClose = useCallback((_event?: Event | React.SyntheticEvent, reason?: string) => {
    if (reason === 'clickaway') return;
    setOpen(false);
  }, []);

  useEffect(() => {
    if (open) {
      const timer = setTimeout(() => setOpen(false), 5000);
      return () => clearTimeout(timer);
    }
  }, [open]);

  const message = notification
    ? notification.is_update
      ? `Updating ${notification.extension_name}`
      : `Installing ${notification.extension_name}`
    : '';

  return (
    <Snackbar
      open={open}
      autoHideDuration={5000}
      onClose={handleClose}
      TransitionComponent={SlideUp}
      anchorOrigin={{ vertical: 'bottom', horizontal: 'right' }}
    >
      <Alert
        onClose={handleClose}
        severity="info"
        variant="filled"
        sx={{ width: '100%' }}
      >
        {message}
      </Alert>
    </Snackbar>
  );
}
