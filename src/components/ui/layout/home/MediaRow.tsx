import { useEffect, useRef, useState, type ReactNode } from 'react';
import {
  Box,
  Button,
  IconButton,
  Skeleton,
  Typography,
  useTheme,
} from '@mui/material';
import ChevronLeftIcon from '@mui/icons-material/ChevronLeft';
import ChevronRightIcon from '@mui/icons-material/ChevronRight';

const CARD_GAP = 16;
const MIN_CARD_WIDTH = 140;
const MAX_CARD_WIDTH = 190;
const MIN_PER_VIEW = 2;
const MAX_PER_VIEW = 8;

interface MediaRowProps {
  title: string;
  items: any[];
  renderCard: (item: any, index: number) => ReactNode;
  loading?: boolean;
  error?: boolean;
  onRetry?: () => void;
  skeletonCount?: number;
  seeAllTo?: string;
  onSeeAll?: () => void;
}

function CardSkeleton({ width }: { width: number }) {
  const theme = useTheme();
  const fill = theme.palette.action.hover;
  return (
    <Box
      sx={{
        width,
        flexShrink: 0,
        scrollSnapAlign: 'start',
        p: 1,
        borderRadius: '14px',
        bgcolor: theme.palette.background.paper,
        border: `1px solid ${theme.palette.divider}`,
      }}
    >
      <Box sx={{ width: '100%', aspectRatio: '2 / 3', borderRadius: '12px', overflow: 'hidden', bgcolor: fill }}>
        <Skeleton
          variant="rectangular"
          animation="wave"
          sx={{ width: '100%', height: '100%', transform: 'none', bgcolor: fill }}
        />
      </Box>
      <Box sx={{ mt: 1, height: 18, borderRadius: '4px', overflow: 'hidden' }}>
        <Skeleton variant="text" animation="wave" sx={{ width: '90%', transform: 'none', bgcolor: fill }} />
      </Box>
      <Box sx={{ mt: 0.5, height: 14, width: '55%', borderRadius: '4px', overflow: 'hidden' }}>
        <Skeleton variant="text" animation="wave" sx={{ transform: 'none', bgcolor: fill }} />
      </Box>
    </Box>
  );
}

export function MediaRow({
  title,
  items,
  renderCard,
  loading = false,
  error = false,
  onRetry,
  skeletonCount = 6,
  seeAllTo,
  onSeeAll,
}: MediaRowProps) {
  const theme = useTheme();
  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const [cardWidth, setCardWidth] = useState(180);
  const [perView, setPerView] = useState(6);

  useEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;

    const measure = () => {
      const width = el.clientWidth;
      if (width <= 0) return;
      const count = Math.max(
        MIN_PER_VIEW,
        Math.min(MAX_PER_VIEW, Math.floor((width + CARD_GAP) / (MIN_CARD_WIDTH + CARD_GAP))),
      );
      const raw = Math.floor((width - CARD_GAP * (count - 1)) / count);
      const clamped = Math.max(MIN_CARD_WIDTH, Math.min(MAX_CARD_WIDTH, raw));
      setPerView(count);
      setCardWidth(clamped);
    };

    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const scrollByPage = (direction: 1 | -1) => {
    const el = scrollerRef.current;
    if (!el) return;
    el.scrollBy({ left: direction * (cardWidth + CARD_GAP) * perView, behavior: 'smooth' });
  };

  const showSkeleton = loading && items.length === 0;
  if (!showSkeleton && !error && items.length === 0) return null;

  const canSeeAll = Boolean(seeAllTo || onSeeAll);

  return (
    <Box sx={{ mb: 4, width: '100%', minWidth: 0 }}>
      <Box
        sx={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 1,
          mb: 1.5,
        }}
      >
        <Typography
          variant="h6"
          sx={{ color: theme.palette.text.primary, fontWeight: 'bold', lineHeight: 1.3 }}
        >
          {title}
        </Typography>
        {canSeeAll && (
          <Button
            size="small"
            variant="text"
            onClick={onSeeAll}
            sx={{
              textTransform: 'none',
              color: theme.palette.text.secondary,
              '&:hover': { color: theme.palette.text.primary, bgcolor: 'transparent' },
            }}
          >
            See all
          </Button>
        )}
      </Box>

      {error && !showSkeleton ? (
        <Box
          sx={{
            display: 'flex',
            alignItems: 'center',
            gap: 2,
            p: 2,
            border: `1px dashed ${theme.palette.divider}`,
            borderRadius: 2,
          }}
        >
          <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
            Failed to load {title.toLowerCase()}.
          </Typography>
          {onRetry && (
            <Button size="small" variant="outlined" onClick={onRetry} sx={{ textTransform: 'none' }}>
              Retry
            </Button>
          )}
        </Box>
      ) : (
        <Box
          sx={{
            position: 'relative',
            width: '100%',
            minWidth: 0,
            '&:hover .row-arrow': { opacity: 1 },
            '@media (hover: none)': { '& .row-arrow': { display: 'none' } },
          }}
        >
          <IconButton
            className="row-arrow"
            aria-label={`Scroll ${title} left`}
            size="small"
            onClick={() => scrollByPage(-1)}
            sx={{
              position: 'absolute',
              left: -8,
              top: 'calc(40% - 18px)',
              zIndex: 2,
              opacity: 0,
              transition: 'opacity 160ms ease',
              bgcolor: theme.palette.background.paper,
              border: `1px solid ${theme.palette.divider}`,
              boxShadow: theme.customShadows?.sm || '0 2px 8px rgba(0,0,0,0.2)',
              '&:hover': { bgcolor: theme.palette.background.paper },
            }}
          >
            <ChevronLeftIcon fontSize="small" />
          </IconButton>
          <IconButton
            className="row-arrow"
            aria-label={`Scroll ${title} right`}
            size="small"
            onClick={() => scrollByPage(1)}
            sx={{
              position: 'absolute',
              right: -8,
              top: 'calc(40% - 18px)',
              zIndex: 2,
              opacity: 0,
              transition: 'opacity 160ms ease',
              bgcolor: theme.palette.background.paper,
              border: `1px solid ${theme.palette.divider}`,
              boxShadow: theme.customShadows?.sm || '0 2px 8px rgba(0,0,0,0.2)',
              '&:hover': { bgcolor: theme.palette.background.paper },
            }}
          >
            <ChevronRightIcon fontSize="small" />
          </IconButton>

          <Box
            ref={scrollerRef}
            sx={{
              display: 'flex',
              gap: `${CARD_GAP}px`,
              overflowX: 'auto',
              scrollSnapType: 'x proximity',
              scrollBehavior: 'smooth',
              width: '100%',
              minWidth: 0,
              '&::-webkit-scrollbar': { display: 'none' },
              msOverflowStyle: 'none',
              scrollbarWidth: 'none',
            }}
          >
            {showSkeleton
              ? Array.from({ length: skeletonCount }).map((_, index) => (
                  <CardSkeleton key={`skeleton-${index}`} width={cardWidth} />
                ))
              : items.map((item: any, index: number) => (
                  <Box
                    key={`${item?.id ?? item?.ext_id ?? 'item'}-${index}`}
                    sx={{
                      flexShrink: 0,
                      width: cardWidth,
                      minWidth: 0,
                      overflow: 'hidden',
                      scrollSnapAlign: 'start',
                    }}
                  >
                    {renderCard(item, index)}
                  </Box>
                ))}
          </Box>
        </Box>
      )}
    </Box>
  );
}