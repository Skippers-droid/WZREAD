import { useState, useEffect, useCallback } from 'react';
import { Snackbar, Slide } from '@mui/material';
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
      <div
        onClick={handleClose}
        style={{
          background: 'rgba(255, 255, 255, 0.1)',
          backdropFilter: 'blur(12px)',
          WebkitBackdropFilter: 'blur(12px)',
          border: '1px solid rgba(255, 255, 255, 0.2)',
          borderRadius: '12px',
          padding: '12px 20px',
          color: '#ffffff',
          fontSize: '14px',
          fontWeight: 500,
          cursor: 'pointer',
          boxShadow: '0 8px 32px rgba(0, 0, 0, 0.3)',
          minWidth: '200px',
        }}
      >
        {message}
      </div>
    </Snackbar>
  );
}
