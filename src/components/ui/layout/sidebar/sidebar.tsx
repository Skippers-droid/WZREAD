import { useEffect, useState } from 'react'
import { Link, useLocation } from 'react-router-dom'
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
import LibraryIcon from '@mui/icons-material/CollectionsBookmark'
import SearchIcon from '@mui/icons-material/Search'
import SettingsIcon from '@mui/icons-material/Settings'
import WidgetsIcon from '@mui/icons-material/Widgets'
import BarChartIcon from '@mui/icons-material/BarChart'
import { ThemeSlot } from '~/components/ui/theme/ThemeSlot'
import { useThemePack } from '~/components/theme/ThemePack'

const drawerWidth = 80
const mobileDrawerHeight = 60

export function Sidebar() {
  const theme = useTheme()
  const isMobile = useMediaQuery(theme.breakpoints.down('sm'))
  const location = useLocation()
  const { packTheme } = useThemePack()
  const [navHidden, setNavHidden] = useState(false)
  const [selectionActive, setSelectionActive] = useState(false)

  const glassBg = theme.palette.glass.main
  const glassBorder = `1px solid ${theme.palette.divider}`

  const themeTabs = (packTheme?.frames ?? []).filter((frame) => frame.slot === 'tab')

  const itemSx = (active: boolean) => ({
    justifyContent: 'center',
    px: 2,
    py: 1.5,
    borderRadius: 1,
    mx: 1,
    bgcolor: active ? `${theme.palette.primary.main}1f` : 'transparent',
    '&:hover': {
      bgcolor: theme.palette.action.hover,
    },
  })

  const iconSx = (active: boolean) => ({
    minWidth: 0,
    justifyContent: 'center',
    color: active ? theme.palette.primary.main : theme.palette.text.secondary,
  })

  const isActive = (path: string) => location.pathname === path

  useEffect(() => {
    const onSelection = (event: Event) => {
      setSelectionActive(Boolean((event as CustomEvent).detail))
    }
    window.addEventListener('wz:chapter-selection', onSelection as EventListener)
    return () => window.removeEventListener('wz:chapter-selection', onSelection as EventListener)
  }, [])

  useEffect(() => {
    if (!isMobile) {
      setNavHidden(false)
      return
    }
    const main = document.querySelector('main')
    const element = main instanceof HTMLElement ? main : null
    const getY = () => (element ? element.scrollTop : window.scrollY)
    let last = getY()
    const onScroll = () => {
      const y = getY()
      if (y <= 24) {
        setNavHidden(false)
      } else if (y > last + 4) {
        setNavHidden(true)
      } else if (y < last - 4) {
        setNavHidden(false)
      }
      last = y
    }
    const target: HTMLElement | Window = element ?? window
    target.addEventListener('scroll', onScroll, { passive: true })
    return () => target.removeEventListener('scroll', onScroll)
  }, [isMobile])

  if (isMobile) {
    if (selectionActive) return null
    return (
      <Box
        data-ui="nav.mobile"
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
          transform: navHidden ? 'translateY(100%)' : 'translateY(0)',
          transition: 'transform 200ms ease, opacity 200ms ease',
          opacity: navHidden ? 0 : 1,
          pointerEvents: navHidden ? 'none' : 'auto',
          borderTop: glassBorder,
          boxShadow: '0 -4px 24px rgba(0, 0, 0, 0.25)',
          display: 'flex',
          justifyContent: 'space-around',
          alignItems: 'center',
          px: 2,
        }}
      >
        {[
                  { to: '/library', icon: <LibraryIcon />, dataUi: 'nav.item.library' },
                  { to: '/browse', icon: <SearchIcon />, dataUi: 'nav.item.browse' },
                  { to: '/statistics', icon: <BarChartIcon />, dataUi: 'nav.item.statistics' },
                  { to: '/settings', icon: <SettingsIcon />, dataUi: 'nav.item.settings' },
                ].map((item) => (
          <ListItemButton
            key={item.to}
            component={Link}
            to={item.to}
            data-ui={item.dataUi}
            sx={{
              justifyContent: 'center',
              alignItems: 'center',
              flexDirection: 'row',
              flex: 1,
              px: 1,
              py: 1.5,
              borderRadius: 2,
              '&:hover': {
                bgcolor: theme.palette.action.hover,
              },
            }}
          >
            <ListItemIcon
              sx={{
                minWidth: 0,
                justifyContent: 'center',
                color: isActive(item.to)
                  ? theme.palette.primary.main
                  : theme.palette.text.secondary,
                fontSize: '1.6rem',
              }}
            >
              {item.icon}
            </ListItemIcon>
          </ListItemButton>
        ))}
      </Box>
    )
  }

  return (
    <Drawer
      data-ui="nav.sidebar"
      variant="permanent"
      sx={{
        width: drawerWidth,
        flexShrink: 0,
        '& .MuiDrawer-paper': {
          width: drawerWidth,
          boxSizing: 'border-box',
          overflowX: 'hidden',
          borderRight: glassBorder,
          background: theme.palette.mode === 'dark' ? 'rgba(26, 22, 24, 0.45)' : 'rgba(255, 255, 255, 0.45)',
          backdropFilter: 'blur(24px) saturate(160%)',
          WebkitBackdropFilter: 'blur(24px) saturate(160%)',
          boxShadow: '4px 0 24px rgba(0, 0, 0, 0.15)',
          display: 'flex',
          flexDirection: 'column',
        },
      }}
    >
      <Box sx={{ flexGrow: 1, overflow: 'auto' }}>
        <List>
                  <ListItem disablePadding sx={{ mb: 1 }}>
                      <Tooltip title="Library" placement="right">
                        <ListItemButton
                          component={Link}
                          to="/library"
                          data-ui="nav.item.library"
                          selected={isActive('/library')}
                          sx={itemSx(isActive('/library'))}
                        >
                          <ListItemIcon sx={iconSx(isActive('/library'))}>
                            <LibraryIcon />
                          </ListItemIcon>
                        </ListItemButton>
                      </Tooltip>
                    </ListItem>

                    <ListItem disablePadding sx={{ mb: 1 }}>
                      <Tooltip title="Browse" placement="right">
              <ListItemButton
                component={Link}
                to="/browse"
                data-ui="nav.item.browse"
                selected={isActive('/browse')}
                sx={itemSx(isActive('/browse'))}
              >
                <ListItemIcon sx={iconSx(isActive('/browse'))}>
                  <SearchIcon />
                </ListItemIcon>
              </ListItemButton>
            </Tooltip>
          </ListItem>

          <ListItem disablePadding sx={{ mb: 1 }}>
            <Tooltip title="Statistics" placement="right">
              <ListItemButton
                component={Link}
                to="/statistics"
                data-ui="nav.item.statistics"
                selected={isActive('/statistics')}
                sx={itemSx(isActive('/statistics'))}
              >
                <ListItemIcon sx={iconSx(isActive('/statistics'))}>
                  <BarChartIcon />
                </ListItemIcon>
              </ListItemButton>
            </Tooltip>
          </ListItem>

          {themeTabs.map((frame, index) => {
            const to = `/theme-tab/${index}`
            const active = isActive(to)
            return (
              <ListItem key={`${frame.entry}-${index}`} disablePadding sx={{ mb: 1 }}>
                <Tooltip title="Theme tab" placement="right">
                  <ListItemButton
                    component={Link}
                    to={to}
                    data-ui="nav.item.theme-tab"
                    selected={active}
                    sx={itemSx(active)}
                  >
                    <ListItemIcon sx={iconSx(active)}>
                      <WidgetsIcon />
                    </ListItemIcon>
                  </ListItemButton>
                </Tooltip>
              </ListItem>
            )
          })}
        </List>
      </Box>

      <ThemeSlot name="sidebar.bottom" />

      <List sx={{ pb: 1 }}>
        <ListItem disablePadding>
          <Tooltip title="Settings" placement="right">
            <ListItemButton
              component={Link}
              to="/settings"
              data-ui="nav.item.settings"
              selected={isActive('/settings')}
              sx={itemSx(isActive('/settings'))}
            >
              <ListItemIcon sx={iconSx(isActive('/settings'))}>
                <SettingsIcon />
              </ListItemIcon>
            </ListItemButton>
          </Tooltip>
        </ListItem>
      </List>
    </Drawer>
  )
}