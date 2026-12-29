import { useEffect, useState } from 'react';
import { Box, Dialog, IconButton, Tooltip, useMediaQuery, useTheme } from '@mui/material';
import CloseIcon from '@mui/icons-material/Close';
import DownloadIcon from '@mui/icons-material/Download';
import RotateRightIcon from '@mui/icons-material/RotateRight';
import FlipIcon from '@mui/icons-material/Flip';

interface ImagePreviewProps {
  open: boolean;
  src?: string;
  title?: string;
  onClose: () => void;
}

export function ImagePreview({ open, src, title, onClose }: ImagePreviewProps) {
  const theme = useTheme();
  const isMobile = useMediaQuery(theme.breakpoints.down('sm'));
  const [rotation, setRotation] = useState(0);
  const [flipped, setFlipped] = useState(false);

  useEffect(() => {
    if (open) {
      setRotation(0);
      setFlipped(false);
    }
  }, [open]);

  const handleDownload = async () => {
    if (!src) return;
    try {
      const response = await fetch(src, { referrerPolicy: 'no-referrer' });
      const blob = await response.blob();
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = `${(title || 'image').replace(/[^\w\-]+/g, '_')}.${blob.type.includes('png') ? 'png' : 'jpg'}`;
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      URL.revokeObjectURL(url);
    } catch {}
  };

  const toolBtn = {
    color: '#fff',
    bgcolor: 'rgba(0,0,0,0.5)',
    backdropFilter: 'blur(10px)',
    '&:hover': { bgcolor: 'rgba(0,0,0,0.7)' },
  } as const;

  return (
    <Dialog
      open={open}
      onClose={onClose}
      maxWidth={false}
      fullWidth
      fullScreen={isMobile}
      PaperProps={{
        sx: {
          bgcolor: 'transparent',
          boxShadow: 'none',
          overflow: 'hidden',
          m: 0,
        },
      }}
    >
      <Box
        onClick={(e) => {
          if (e.target === e.currentTarget) onClose();
        }}
        sx={{
          position: 'fixed',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          bgcolor: 'rgba(0,0,0,0.65)',
          backdropFilter: 'blur(14px)',
          p: { xs: 1, sm: 4 },
        }}
      >
        {src && (
          <Box
            component="img"
            src={src}
            alt={title || ''}
            referrerPolicy="no-referrer"
            onClick={(e: React.MouseEvent) => e.stopPropagation()}
            sx={{
              maxWidth: '92vw',
              maxHeight: isMobile ? '78vh' : '86vh',
              objectFit: 'contain',
              borderRadius: 2,
              boxShadow: '0 20px 60px rgba(0,0,0,0.5)',
              transform: `rotate(${rotation}deg) scaleX(${flipped ? -1 : 1})`,
              transition: 'transform 200ms ease',
            }}
          />
        )}

        <Box
          onClick={(e) => e.stopPropagation()}
          sx={{
            position: 'fixed',
            top: 16,
            right: 16,
            display: 'flex',
            gap: 1,
          }}
        >
          {!isMobile && (
            <>
              <Tooltip title="Rotate">
                <IconButton onClick={() => setRotation((r) => (r + 90) % 360)} sx={toolBtn}>
                  <RotateRightIcon />
                </IconButton>
              </Tooltip>
              <Tooltip title="Flip">
                <IconButton onClick={() => setFlipped((f) => !f)} sx={toolBtn}>
                  <FlipIcon />
                </IconButton>
              </Tooltip>
            </>
          )}
          <Tooltip title="Download">
            <IconButton onClick={() => void handleDownload()} sx={toolBtn}>
              <DownloadIcon />
            </IconButton>
          </Tooltip>
          <Tooltip title="Close">
            <IconButton onClick={onClose} sx={toolBtn}>
              <CloseIcon />
            </IconButton>
          </Tooltip>
        </Box>
      </Box>
    </Dialog>
  );
}
