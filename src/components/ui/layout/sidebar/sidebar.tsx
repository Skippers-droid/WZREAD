import { Link } from 'react-router-dom'
import {
  Drawer,
  Box,
  List,
  ListItem,
  ListItemButton,
  ListItemIcon,
  Tooltip,
  useMediaQuery,
  useTheme,
} from '@mui/material'
import HomeIcon from '@mui/icons-material/Home'
import SearchIcon from '@mui/icons-material/Search'
import SettingsIcon from '@mui/icons-material/Settings'

const drawerWidth = 80
const mobileDrawerHeight = 60

export function Sidebar() {
  const theme = useTheme()
  const isMobile = useMediaQuery(theme.breakpoints.down('sm'))

  const isDark = theme.palette.mode === 'dark'
  const glassBg = isDark
    ? 'linear-gradient(180deg, rgba(20, 20, 20, 0.45), rgba(20, 20, 20, 0.35))'
    : 'linear-gradient(180deg, rgba(255, 255, 255, 0.5), rgba(255, 255, 255, 0.3))'
  const glassBorder = `1px solid ${isDark ? 'rgba(255, 255, 255, 0.10)' : 'rgba(0, 0, 0, 0.08)'}`

  if (isMobile) {
    return (
      <Box
        sx={{
          position: 'fixed',
          bottom: 0,
          left: 0,
          right: 0,
          zIndex: 1100,
          height: mobileDrawerHeight,
          background: glassBg,
          backdropFilter: 'blur(20px) saturate(120%)',
          WebkitBackdropFilter: 'blur(20px) saturate(120%)',
          borderTop: glassBorder,
          boxShadow: '0 -4px 24px rgba(0, 0, 0, 0.25)',
          display: 'flex',
          justifyContent: 'space-around',
          alignItems: 'center',
          px: 2,
        }}
      >
        <ListItemButton
          component={Link}
          to="/"
          sx={{
            justifyContent: 'center',
            alignItems: 'center',
            flexDirection: 'column',
            px: 1,
            py: 0.5,
            borderRadius: 1,
            minWidth: 56,
            '&:hover': {
              bgcolor: theme.palette.action.hover,
            },
          }}
        >
          <ListItemIcon
            sx={{
              minWidth: 0,
              justifyContent: 'center',
              color: theme.palette.text.secondary,
              fontSize: '1.5rem',
            }}
          >
            <HomeIcon />
          </ListItemIcon>
          <Box
            component="span"
            sx={{
              fontSize: '0.6rem',
              color: theme.palette.text.secondary,
              mt: 0.25,
            }}
          >
            Home
          </Box>
        </ListItemButton>

        <ListItemButton
          component={Link}
          to="/browse"
          sx={{
            justifyContent: 'space-between',
            alignItems: 'center',
            flexDirection: 'row',
            px: 1,
            py: 0.5,
            borderRadius: 1,
            minWidth: 56,
            '&:hover': {
              bgcolor: theme.palette.action.hover,
            },
          }}
        >
          <Box
            component="span"
            sx={{
              fontSize: '0.6rem',
              color: theme.palette.text.secondary,
            }}
          >
            Browse
          </Box>
          <ListItemIcon
            sx={{
              minWidth: 0,
              justifyContent: 'center',
              color: theme.palette.text.secondary,
              fontSize: '1.5rem',
              ml: 1,
            }}
          >
            <SearchIcon />
          </ListItemIcon>
        </ListItemButton>

        <ListItemButton
          component={Link}
          to="/settings"
          sx={{
            justifyContent: 'center',
            alignItems: 'center',
            flexDirection: 'column',
            px: 1,
            py: 0.5,
            borderRadius: 1,
            minWidth: 56,
            '&:hover': {
              bgcolor: theme.palette.action.hover,
            },
          }}
        >
          <ListItemIcon
            sx={{
              minWidth: 0,
              justifyContent: 'center',
              color: theme.palette.text.secondary,
              fontSize: '1.5rem',
            }}
          >
            <SettingsIcon />
          </ListItemIcon>
          <Box
            component="span"
            sx={{
              fontSize: '0.6rem',
              color: theme.palette.text.secondary,
              mt: 0.25,
            }}
          >
            Settings
          </Box>
        </ListItemButton>
      </Box>
    )
  }

  return (
    <Drawer
      variant="permanent"
      sx={{
        width: drawerWidth,
        flexShrink: 0,
        '& .MuiDrawer-paper': {
          width: drawerWidth,
          boxSizing: 'border-box',
          overflowX: 'hidden',
          borderRight: glassBorder,
          background: glassBg,
          backdropFilter: 'blur(20px) saturate(120%)',
          WebkitBackdropFilter: 'blur(20px) saturate(120%)',
          boxShadow: '4px 0 24px rgba(0, 0, 0, 0.25)',
        },
      }}
    >
      <Box sx={{ overflow: 'auto', mt: 0 }}>
        <List>
          <ListItem disablePadding sx={{ mb: 1 }}>
            <Tooltip title="Home" placement="right">
              <ListItemButton
                component={Link}
                to="/"
                sx={{
                  justifyContent: 'center',
                  px: 2,
                  py: 1.5,
                  borderRadius: 1,
                  mx: 1,
                  bgcolor: 'transparent',
                  '&:hover': {
                    bgcolor: theme.palette.action.hover,
                  },
                }}
              >
                <ListItemIcon
                  sx={{
                    minWidth: 0,
                    justifyContent: 'center',
                    color: theme.palette.text.secondary,
                  }}
                >
                  <HomeIcon />
                </ListItemIcon>
              </ListItemButton>
            </Tooltip>
          </ListItem>

          <ListItem disablePadding sx={{ mb: 1 }}>
            <Tooltip title="Browse" placement="right">
              <ListItemButton
                component={Link}
                to="/browse"
                sx={{
                  justifyContent: 'center',
                  px: 2,
                  py: 1.5,
                  borderRadius: 1,
                  mx: 1,
                  bgcolor: 'transparent',
                  '&:hover': {
                    bgcolor: theme.palette.action.hover,
                  },
                }}
              >
                <ListItemIcon
                  sx={{
                    minWidth: 0,
                    justifyContent: 'center',
                    color: theme.palette.text.secondary,
                  }}
                >
                  <SearchIcon />
                </ListItemIcon>
              </ListItemButton>
            </Tooltip>
          </ListItem>

          <ListItem disablePadding>
            <Tooltip title="Settings" placement="right">
              <ListItemButton
                component={Link}
                to="/settings"
                sx={{
                  justifyContent: 'center',
                  px: 2,
                  py: 1.5,
                  borderRadius: 1,
                  mx: 1,
                  bgcolor: 'transparent',
                  '&:hover': {
                    bgcolor: theme.palette.action.hover,
                  },
                }}
              >
                <ListItemIcon
                  sx={{
                    minWidth: 0,
                    justifyContent: 'center',
                    color: theme.palette.text.secondary,
                  }}
                >
                  <SettingsIcon />
                </ListItemIcon>
              </ListItemButton>
            </Tooltip>
          </ListItem>
        </List>
      </Box>
    </Drawer>
  )
}