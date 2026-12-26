import { useParams, useNavigate } from 'react-router-dom';
import {
  Box,
  CssBaseline,
  Container,
  Typography,
  CircularProgress,
  Grid,
  ToggleButton,
  ToggleButtonGroup,
  Chip,
  IconButton,
  Paper,
  useTheme,
  Button,
  Pagination,
} from '@mui/material';
import ArrowBackIcon from '@mui/icons-material/ArrowBack';
import WhatshotIcon from '@mui/icons-material/Whatshot';
import NewReleasesIcon from '@mui/icons-material/NewReleases';
import FilterListIcon from '@mui/icons-material/FilterList';
import { useExtensionContent } from '~/components';
import { PyrenzCard, FilterDialog, SkeletonCard } from '~/components';

export function ExtensionPage() {
  const theme = useTheme();
  const { extensionId } = useParams<{ extensionId: string }>();
  const navigate = useNavigate();

  const {
    items,
    isLoading,
    sourceLoading,
    extensionInfo,
    viewMode,
    filterDialogOpen,
    filterParams,
    handleViewChange,
    handleFilterApply,
    handleFilterReset,
    updateFilterParams,
    setFilterDialogOpen,
    loadMore,
    setPage,
    hasMore,
    total,
    page,
    error,
    success,
  } = useExtensionContent({ extensionId });

  const handleBack = () => {
    navigate('/browse');
  };

  const handleItemClick = (item: any) => {
    if (extensionId && item.slug) {
      navigate(`/details/${extensionId}/${item.slug}`);
    }
  };

  const renderSkeletonGrid = (count: number) => (
    <Grid container spacing={3}>
      {Array.from({ length: count }).map((_, index) => (
        <Grid item xs={6} sm={4} md={3} lg={2} key={`skeleton-${index}`}>
          <SkeletonCard height={340} sx={{ width: '100%' }} />
        </Grid>
      ))}
    </Grid>
  );

  if (sourceLoading) {
    return (
      <Box sx={{ minHeight: '100vh' }}>
        <CssBaseline />
        <Container maxWidth="xl" sx={{ py: 4 }}>
          {renderSkeletonGrid(12)}
        </Container>
      </Box>
    );
  }

  if (!extensionInfo) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: '100vh' }}>
        <Typography variant="h5" color={theme.palette.text.secondary}>
          Extension not found: {extensionId}
        </Typography>
      </Box>
    );
  }

  const totalPages = Math.ceil(total / 20) || 1;

  const extensionKind: string =
    ((extensionInfo as any)?.kind as string | undefined)?.toLowerCase() || 'comic';

  return (
    <Box sx={{ minHeight: '100vh' }}>
      <CssBaseline />
      <Container maxWidth="xl" sx={{ py: 4 }}>
        <IconButton
          onClick={handleBack}
          sx={{
            color: theme.palette.text.primary,
            mb: 3,
          }}
        >
          <ArrowBackIcon />
        </IconButton>

        <Paper
          elevation={0}
          sx={{
            p: 4,
            mb: 4,
            borderRadius: 3,
            border: `1px solid ${theme.palette.divider}`,
            display: 'flex',
            gap: 4,
            alignItems: 'flex-start',
            background: 'linear-gradient(135deg, rgba(255,255,255,0.05), rgba(255,255,255,0.02))',
            backdropFilter: 'blur(16px)',
            WebkitBackdropFilter: 'blur(16px)',
            boxShadow: '0 8px 32px rgba(0,0,0,0.2)',
          }}
        >
          {extensionInfo.cover ? (
            <Box
              component="img"
              src={extensionInfo.cover}
              referrerPolicy="no-referrer"
              alt={extensionInfo.name}
              sx={{
                width: 120,
                height: 120,
                borderRadius: 2,
                objectFit: 'cover',
                flexShrink: 0,
                border: `1px solid ${theme.palette.divider}`,
                boxShadow: '0 4px 12px rgba(0,0,0,0.3)',
              }}
            />
          ) : (
            <Box
              sx={{
                width: 120,
                height: 120,
                borderRadius: 2,
                bgcolor: `${theme.palette.primary.main}1a`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                flexShrink: 0,
                border: `1px solid ${theme.palette.divider}`,
              }}
            >
              <Typography variant="h2" sx={{ color: `${theme.palette.primary.main}80` }}>
                {extensionInfo.name.charAt(0).toUpperCase()}
              </Typography>
            </Box>
          )}

          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Typography variant="h4" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1, fontSize: { xs: '1.5rem', sm: '2rem', md: '2.5rem' }, overflowWrap: 'break-word', wordBreak: 'break-word' }}>
              {extensionInfo.name}
            </Typography>
            {extensionInfo.description && (
              <Typography variant="body1" sx={{ color: theme.palette.text.secondary, mb: 2 }}>
                {extensionInfo.description}
              </Typography>
            )}
            <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
              <Chip
                label={`v${extensionInfo.version || '1.0.0'}`}
                size="small"
                sx={{
                  bgcolor: theme.palette.action.hover,
                  color: theme.palette.text.secondary,
                }}
              />
              {extensionInfo.author && (
                <Chip
                  label={`by ${extensionInfo.author}`}
                  size="small"
                  sx={{
                    bgcolor: theme.palette.action.hover,
                    color: theme.palette.text.secondary,
                  }}
                />
              )}
              {extensionInfo.isActive && (
                <Chip
                  label="Active"
                  size="small"
                  sx={{
                    bgcolor: `${theme.palette.primary.main}33`,
                    color: theme.palette.primary.main,
                  }}
                />
              )}
              {extensionKind !== 'comic' && (
                <Chip
                  label={extensionKind.charAt(0).toUpperCase() + extensionKind.slice(1)}
                  size="small"
                  sx={{
                    bgcolor: `${theme.palette.secondary.main}33`,
                    color: theme.palette.secondary.main,
                  }}
                />
              )}
            </Box>
          </Box>
        </Paper>

        <Box sx={{ mb: 3, display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 2 }}>
          <ToggleButtonGroup
            value={viewMode}
            exclusive
            onChange={(_event, newMode) => {
              if (newMode !== null) {
                handleViewChange(newMode);
              }
            }}
            aria-label="view mode"
          >
            <ToggleButton value="popular" aria-label="popular">
              <WhatshotIcon sx={{ mr: 1 }} />
              Popular
            </ToggleButton>
            <ToggleButton value="latest" aria-label="latest">
              <NewReleasesIcon sx={{ mr: 1 }} />
              Latest
            </ToggleButton>
            <ToggleButton value="filtered" aria-label="filter">
              <FilterListIcon sx={{ mr: 1 }} />
              Filter
            </ToggleButton>
          </ToggleButtonGroup>

          <Typography variant="body2" sx={{ color: theme.palette.text.disabled }}>
            {isLoading ? 'Loading...' : `Page ${page} of ${totalPages} (${items.length} items)`}
          </Typography>
        </Box>

        {isLoading && items.length === 0 ? (
          renderSkeletonGrid(12)
        ) : items.length > 0 ? (
          <>
            <Grid container spacing={3}>
              {items.map((item: any, index: number) => (
                <Grid item xs={6} sm={4} md={3} lg={2} key={`${item.id || item.slug}-${index}`}>
                  <PyrenzCard
                    sx={{
                      p: 0,
                      overflow: 'hidden',
                      cursor: 'pointer',
                      transition: 'all 0.3s cubic-bezier(0.4, 0, 0.2, 1)',
                      '&:hover': {
                        transform: 'scale(1.05)',
                        borderColor: theme.palette.primary.main,
                        boxShadow: theme.customShadows?.lg || '0 8px 32px rgba(0,0,0,0.3)',
                      },
                    }}
                    onClick={() => handleItemClick(item)}
                  >
                    {item.cover ? (
                      <Box
                        component="img"
                        src={item.cover}
                        referrerPolicy="no-referrer"
                        alt={item.title || 'Untitled'}
                        sx={{
                          width: '100%',
                          height: 280,
                          objectFit: 'cover',
                        }}
                      />
                    ) : (
                      <Box
                        sx={{
                          height: 280,
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                          bgcolor: 'rgba(255,255,255,0.03)',
                        }}
                      >
                        <Typography variant="caption" color={theme.palette.text.disabled}>
                          No Cover
                        </Typography>
                      </Box>
                    )}
                    <Box sx={{ p: 1.5 }}>
                      <Typography
                        variant="body2"
                        noWrap
                        sx={{
                          color: theme.palette.text.primary,
                          fontWeight: 'medium',
                          fontSize: '0.9rem',
                        }}
                      >
                        {item.title || 'Untitled'}
                      </Typography>
                      {item.author && (
                        <Typography
                          variant="caption"
                          noWrap
                          sx={{
                            color: theme.palette.text.secondary,
                            display: 'block',
                            mt: 0.5,
                          }}
                        >
                          {item.author}
                        </Typography>
                      )}
                      {item.status && (
                        <Chip
                          label={item.status}
                          size="small"
                          sx={{
                            mt: 1,
                            height: 20,
                            fontSize: '0.6rem',
                            bgcolor: item.status === 'Ongoing' || item.status === 'ONGOING'
                              ? `${theme.palette.success.main}20`
                              : `${theme.palette.warning.main}20`,
                            color: item.status === 'Ongoing' || item.status === 'ONGOING'
                              ? theme.palette.success.main
                              : theme.palette.warning.main,
                          }}
                        />
                      )}
                    </Box>
                  </PyrenzCard>
                </Grid>
              ))}
            </Grid>

            <Box sx={{ display: 'flex', justifyContent: 'center', mt: 4, flexWrap: 'wrap', gap: 2 }}>
              <Pagination
                count={totalPages}
                page={page}
                onChange={(_, value) => {
                  if (value !== null && value !== page) {
                    setPage(value);
                  }
                }}
                color="primary"
                variant="outlined"
                shape="rounded"
                size="small"
                showFirstButton
                showLastButton
                boundaryCount={1}
                siblingCount={1}
                disabled={isLoading}
                sx={{
                  '& .MuiPaginationItem-root': {
                    minWidth: 32,
                    height: 32,
                    fontSize: '0.875rem',
                  },
                  '& .MuiPaginationItem-page.Mui-selected': {
                    backgroundColor: theme.palette.primary.main,
                    color: theme.palette.primary.contrastText,
                    '&:hover': {
                      backgroundColor: theme.palette.primary.dark,
                    },
                  },
                  '& .MuiPaginationItem-ellipsis': {
                    color: theme.palette.text.secondary,
                  },
                }}
              />
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                <Button
                  variant="outlined"
                  size="small"
                  onClick={loadMore}
                  disabled={isLoading || !hasMore}
                  sx={{
                    textTransform: 'none',
                    px: 3,
                    py: 0.5,
                  }}
                >
                  {isLoading ? <CircularProgress size={20} sx={{ color: theme.palette.primary.contrastText }} /> : 'Load More'}
                </Button>
              </Box>
            </Box>
          </>
        ) : (
          (!success && error) ? (
            <Paper
              elevation={0}
              sx={{
                p: 6,
                textAlign: 'center',
                bgcolor: 'rgba(255,255,255,0.03)',
                backdropFilter: 'blur(12px)',
                WebkitBackdropFilter: 'blur(12px)',
                borderRadius: 2,
                border: `1px dashed ${theme.palette.divider}`,
              }}
            >
              <Typography variant="h6" sx={{ color: theme.palette.error.main, mb: 1 }}>
                {error}
              </Typography>
            </Paper>
          ) : (
            <Paper
              elevation={0}
              sx={{
                p: 6,
                textAlign: 'center',
                bgcolor: 'rgba(255,255,255,0.03)',
                backdropFilter: 'blur(12px)',
                WebkitBackdropFilter: 'blur(12px)',
                borderRadius: 2,
                border: `1px dashed ${theme.palette.divider}`,
              }}
            >
              <Typography variant="h6" sx={{ color: theme.palette.text.secondary, mb: 1 }}>
                No items found
              </Typography>
              <Typography variant="body2" sx={{ color: theme.palette.text.disabled }}>
                Try switching to a different view mode
              </Typography>
            </Paper>
          )
        )}
      </Container>
      <FilterDialog
        open={filterDialogOpen}
        onClose={() => setFilterDialogOpen(false)}
        filterParams={filterParams}
        onFilterChange={updateFilterParams}
        onApply={handleFilterApply}
        onReset={handleFilterReset}
      />
    </Box>
  );
}