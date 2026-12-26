import type { Theme } from '@mui/material/styles';

const glassSurface = (theme: Theme, opacity = 0.06) =>
  theme.palette.mode === 'dark'
    ? `rgba(255, 255, 255, ${opacity * 0.55})`
    : `rgba(0, 0, 0, ${opacity * 0.35})`;

const glassBorder = (theme: Theme) =>
  theme.palette.mode === 'dark'
    ? 'rgba(255, 255, 255, 0.08)'
    : 'rgba(0, 0, 0, 0.08)';

const glassHover = (theme: Theme) =>
  theme.palette.mode === 'dark'
    ? 'rgba(255, 255, 255, 0.07)'
    : 'rgba(0, 0, 0, 0.035)';

const glassShadow = (theme: Theme) =>
  theme.palette.mode === 'dark'
    ? '0 4px 16px rgba(0, 0, 0, 0.16), inset 0 1px 0 rgba(255, 255, 255, 0.025)'
    : '0 4px 16px rgba(0, 0, 0, 0.035), inset 0 1px 0 rgba(255, 255, 255, 0.2)';

const glassFocus = (theme: Theme) => ({
  outline: `2px solid ${theme.palette.text.secondary}`,
  outlineOffset: 2,
});

export const MuiButton = {
  styleOverrides: {
    root: ({ theme }: { theme: Theme }) => ({
      borderRadius: '10px',
      textTransform: 'none' as const,
      fontWeight: 600,
      transition:
        'transform 0.2s cubic-bezier(0.4, 0, 0.2, 1), box-shadow 0.2s cubic-bezier(0.4, 0, 0.2, 1), background 0.2s ease, border-color 0.2s ease',
      padding: '6px 16px',
      position: 'relative' as const,
      overflow: 'hidden',
      willChange: 'transform',
      color: theme.palette.text.primary,
      '&:focus-visible': glassFocus(theme),
      '&:hover': {
        transform: 'translateY(-2px)',
      },
      '&:active': {
        transform: 'translateY(0) scale(0.98)',
      },
    }),

    sizeSmall: {
      padding: '4px 12px',
      fontSize: '0.8125rem',
    },

    sizeLarge: {
      padding: '8px 22px',
      fontSize: '0.9375rem',
    },

    contained: ({ theme }: { theme: Theme }) => ({
      background: glassSurface(theme, 0.10),
      color: theme.palette.text.primary,
      border: `1px solid ${glassBorder(theme)}`,
      backdropFilter: 'blur(16px) saturate(140%)',
      WebkitBackdropFilter: 'blur(16px) saturate(140%)',
      boxShadow: glassShadow(theme),

      '&:hover': {
        background: glassSurface(theme, 0.16),
        boxShadow:
          '0 8px 24px rgba(0,0,0,0.10), inset 0 1px 0 rgba(255,255,255,0.12)',
        transform: 'translateY(-2px)',
      },

      '&:active': {
        transform: 'translateY(0) scale(0.98)',
      },

      '&.Mui-disabled': {
        backgroundColor: theme.palette.action.disabledBackground,
        color: theme.palette.action.disabled,
        borderColor: 'transparent',
        boxShadow: 'none',
        transform: 'none',
      },
    }),

    containedSecondary: ({ theme }: { theme: Theme }) => ({
      background: glassSurface(theme, 0.08),
      color: theme.palette.text.primary,
      border: `1px solid ${glassBorder(theme)}`,
      backdropFilter: 'blur(16px)',
      WebkitBackdropFilter: 'blur(16px)',
      boxShadow: glassShadow(theme),

      '&:hover': {
        background: glassSurface(theme, 0.15),
        transform: 'translateY(-2px)',
      },
    }),

    outlined: ({ theme }: { theme: Theme }) => ({
      borderColor: glassBorder(theme),
      color: theme.palette.text.primary,
      backgroundColor: glassSurface(theme, 0.025),
      backdropFilter: 'blur(12px)',
      WebkitBackdropFilter: 'blur(12px)',

      '&:hover': {
        backgroundColor: glassHover(theme),
        borderColor: glassBorder(theme),
        transform: 'translateY(-2px)',
      },

      '&:active': {
        transform: 'translateY(0) scale(0.98)',
      },

      '&.Mui-disabled': {
        borderColor: theme.palette.action.disabledBackground,
        color: theme.palette.action.disabled,
        transform: 'none',
      },
    }),

    text: ({ theme }: { theme: Theme }) => ({
      color: theme.palette.text.primary,
      backgroundColor: 'transparent',

      '&:hover': {
        backgroundColor: glassHover(theme),
        transform: 'translateY(-2px)',
      },

      '&:active': {
        transform: 'translateY(0) scale(0.98)',
      },

      '&.Mui-disabled': {
        color: theme.palette.action.disabled,
        transform: 'none',
      },
    }),
  },
};

export const MuiIconButton = {
  styleOverrides: {
    root: ({ theme }: { theme: Theme }) => ({
      borderRadius: '50%',
      color: theme.palette.text.primary,
      transition: 'all 0.2s cubic-bezier(0.4, 0, 0.2, 1)',

      '&:hover': {
        backgroundColor: glassHover(theme),
        boxShadow: `inset 0 0 0 1px ${glassBorder(theme)}`,
        transform: 'scale(1.05)',
      },

      '&:active': {
        transform: 'scale(0.95)',
      },

      '&:focus-visible': glassFocus(theme),

      '&.Mui-disabled': {
        color: theme.palette.action.disabled,
      },
    }),

    colorPrimary: ({ theme }: { theme: Theme }) => ({
      color: theme.palette.text.primary,
      '&:hover': {
        backgroundColor: glassHover(theme),
      },
    }),

    colorSecondary: ({ theme }: { theme: Theme }) => ({
      color: theme.palette.text.primary,
      '&:hover': {
        backgroundColor: glassHover(theme),
      },
    }),

    colorError: ({ theme }: { theme: Theme }) => ({
      color: theme.palette.error.main,
      '&:hover': {
        backgroundColor: glassHover(theme),
      },
    }),

    colorSuccess: ({ theme }: { theme: Theme }) => ({
      color: theme.palette.success.main,
      '&:hover': {
        backgroundColor: glassHover(theme),
      },
    }),

    colorWarning: ({ theme }: { theme: Theme }) => ({
      color: theme.palette.warning.main,
      '&:hover': {
        backgroundColor: glassHover(theme),
      },
    }),

    colorInfo: ({ theme }: { theme: Theme }) => ({
      color: theme.palette.text.primary,
      '&:hover': {
        backgroundColor: glassHover(theme),
      },
    }),

    sizeSmall: {
      padding: 6,
      '& .MuiSvgIcon-root': {
        fontSize: '1.25rem',
      },
    },

    sizeMedium: {
      padding: 8,
      '& .MuiSvgIcon-root': {
        fontSize: '1.5rem',
      },
    },

    sizeLarge: {
      padding: 12,
      '& .MuiSvgIcon-root': {
        fontSize: '1.75rem',
      },
    },
  },
};

export const MuiToggleButton = {
  styleOverrides: {
    root: ({ theme }: { theme: Theme }) => ({
      borderRadius: '10px',
      padding: '8px 16px',
      color: theme.palette.text.secondary,
      borderColor: glassBorder(theme),
      transition: 'all 0.2s cubic-bezier(0.4, 0, 0.2, 1)',
      textTransform: 'none' as const,
      fontWeight: 500,
      backgroundColor: glassSurface(theme, 0.025),
      backdropFilter: 'blur(12px)',
      WebkitBackdropFilter: 'blur(12px)',

      '&:hover': {
        backgroundColor: glassHover(theme),
        transform: 'translateY(-1px)',
        borderColor: glassBorder(theme),
      },

      '&:active': {
        transform: 'scale(0.98)',
      },

      '&.Mui-selected': {
        color: theme.palette.text.primary,
        backgroundColor: glassSurface(theme, 0.13),
        borderColor:
          theme.palette.mode === 'dark'
            ? 'rgba(255,255,255,0.22)'
            : 'rgba(0,0,0,0.16)',
        boxShadow: glassShadow(theme),

        '&:hover': {
          backgroundColor: glassSurface(theme, 0.18),
          transform: 'translateY(-1px)',
        },

        '&:active': {
          transform: 'scale(0.98)',
        },
      },

      '&.Mui-disabled': {
        color: theme.palette.action.disabled,
        borderColor: theme.palette.action.disabledBackground,
      },
    }),

    sizeSmall: {
      padding: '4px 10px',
      fontSize: '0.8125rem',
    },

    sizeLarge: {
      padding: '10px 20px',
      fontSize: '0.9375rem',
    },
  },
};